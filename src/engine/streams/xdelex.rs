use super::{
    ConsumerGroup, ShardExecutor, StreamId, arity, array, id, id_error, integer, internal_error,
    parse_u64,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Policy {
    KeepRef,
    DelRef,
    Acked,
}

fn options<'a>(mut args: &'a [&'a [u8]]) -> Result<(Policy, &'a [&'a [u8]]), &'static [u8]> {
    let mut policy = None;
    let mut ids = None;
    while let Some((&token, rest)) = args.split_first() {
        if token.eq_ignore_ascii_case(b"IDS") && !rest.is_empty() && ids.is_none() {
            let Some(count) = parse_u64(rest[0])
                .filter(|n| *n > 0 && *n <= i64::MAX as u64 && !rest[0].starts_with(b"0"))
            else {
                return Err(b"-ERR Number of IDs must be a positive integer\r\n");
            };
            // Never reserve or emit a reply from an unverified client count.
            if count > (rest.len() - 1) as u64 {
                return Err(b"-ERR The `numids` parameter must match the number of arguments\r\n");
            }
            let (values, tail) = rest[1..].split_at(count as usize);
            ids = Some(values);
            args = tail;
            continue;
        }
        if policy.is_some() {
            return Err(b"-ERR syntax error\r\n");
        }
        policy = Some(if token.eq_ignore_ascii_case(b"KEEPREF") {
            Policy::KeepRef
        } else if token.eq_ignore_ascii_case(b"DELREF") {
            Policy::DelRef
        } else if token.eq_ignore_ascii_case(b"ACKED") {
            Policy::Acked
        } else {
            return Err(b"-ERR syntax error\r\n");
        });
        args = rest;
    }
    let Some(ids) = ids else {
        return Err(b"-ERR IDS option is required\r\n");
    };
    Ok((policy.unwrap_or(Policy::KeepRef), ids))
}

pub(super) fn remove_pending(group: &mut ConsumerGroup, id: StreamId) -> bool {
    let Some(pending) = group.pending.remove(&id) else {
        return false;
    };
    if let Some(consumer) = group.consumers.get_mut(&pending.consumer) {
        consumer.pending.remove(&id);
    }
    true
}

impl ShardExecutor {
    pub(super) fn xdelex(&self, a: &[&[u8]], out: &mut Vec<u8>) {
        if a.len() < 5 {
            arity("xdelex", out);
            return;
        }
        let Ok(mut data) = self.data.try_borrow_mut() else {
            internal_error(out);
            return;
        };
        let now = self.now(&data);
        data.expire_key(a[1], now);
        let entry = data.entries.get_mut(a[1]);
        if entry.as_ref().is_some_and(|e| e.stream.is_none()) {
            out.extend_from_slice(
                b"-WRONGTYPE Operation against a key holding the wrong kind of value\r\n",
            );
            return;
        }
        let (policy, raw) = match options(&a[2..]) {
            Ok(options) => options,
            Err(error) => {
                out.extend_from_slice(error);
                return;
            }
        };
        let Some(entry) = entry else {
            array(raw.len(), out);
            for _ in raw {
                integer(-1, out);
            }
            return;
        };
        let Some(ids) = raw
            .iter()
            .map(|value| id(value))
            .collect::<Option<Vec<_>>>()
        else {
            id_error(out);
            return;
        };
        let stream = entry.stream.as_mut().expect("checked stream type");
        array(ids.len(), out);
        let mut changed = false;
        let mut removed_bytes = 0;
        for key in ids {
            // Both the group cursor and the PEL matter, even for tombstones.
            if policy == Policy::Acked
                && stream
                    .groups
                    .values()
                    .any(|g| g.last_delivered < key || g.pending.contains_key(&key))
            {
                integer(2, out);
                continue;
            }
            if policy == Policy::DelRef {
                for group in stream.groups.values_mut() {
                    changed |= remove_pending(group, key);
                }
            }
            if let Some(removed) = stream.entries.remove(&key) {
                for (field, value) in &removed.fields {
                    removed_bytes += field.len() + value.len();
                }
                stream.max_deleted = stream.max_deleted.max(key);
                changed = true;
                integer(1, out);
            } else {
                integer(-1, out);
            }
        }
        if changed {
            entry.payload_len -= removed_bytes;
            data.payload_bytes -= removed_bytes;
            data.touch(a[1]);
        }
    }
}
