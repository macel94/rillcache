//! Bounded LATENCY event monitoring.
//!
//! Only events this server actually measures are recorded: `command` duration
//! around a client command attempt and `expire-cycle` around bounded expiry
//! reclamation. There is no fork, AOF-fsync, eviction-cycle or replication
//! latency source, so those series are never fabricated.

#[cfg(test)]
use super::ShardExecutor;
use crate::protocol::encode_bulk;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::Ordering;
use std::time::Duration;

pub(crate) const MAX_SAMPLES: usize = 160;
pub(crate) const DEFAULT_THRESHOLD_MS: u64 = 0;
const COMMAND_EVENT: &str = "command";
const EXPIRE_EVENT: &str = "expire-cycle";

#[derive(Default)]
pub(crate) struct State {
    series: HashMap<&'static str, Series>,
}

struct Series {
    samples: VecDeque<(i64, u64)>,
    max: u64,
}

impl super::ServerServices {
    pub(crate) fn latency_threshold_ms(&self) -> u64 {
        self.latency_monitor_threshold_ms.load(Ordering::Relaxed)
    }

    pub(crate) fn latency_enabled(&self) -> bool {
        self.observers().latency
    }

    pub(crate) fn set_latency_threshold_ms(&self, value: u64) {
        self.latency_monitor_threshold_ms
            .store(value, Ordering::Relaxed);
        self.refresh_observers();
    }

    /// Record one measured event if it reached the configured millisecond
    /// threshold. The lock is taken only for an admitted sample.
    pub(crate) fn record_latency(&self, event: &'static str, elapsed: Duration) {
        let threshold = self.latency_threshold_ms();
        if threshold == 0 {
            return;
        }
        let millis = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX);
        if millis < threshold {
            return;
        }
        let timestamp = self.clock.now_ms().div_euclid(1000);
        let Ok(mut state) = self.latency.write() else {
            return;
        };
        let series = state.series.entry(event).or_insert_with(|| Series {
            samples: VecDeque::new(),
            max: 0,
        });
        series.max = series.max.max(millis);
        series.samples.push_back((timestamp, millis));
        while series.samples.len() > MAX_SAMPLES {
            series.samples.pop_front();
        }
    }

    pub(crate) fn record_command_latency(&self, elapsed: Duration) {
        self.record_latency(COMMAND_EVENT, elapsed);
    }

    pub(crate) fn record_expire_latency(&self, elapsed: Duration) {
        self.record_latency(EXPIRE_EVENT, elapsed);
    }

    pub(super) fn execute_latency(&self, arguments: &[&[u8]], output: &mut Vec<u8>) -> bool {
        let Some(command) = arguments.first() else {
            return false;
        };
        if !command.eq_ignore_ascii_case(b"LATENCY") {
            return false;
        }
        let Some(subcommand) = arguments.get(1) else {
            output.extend_from_slice(b"-ERR wrong number of arguments for 'latency' command\r\n");
            return true;
        };
        if subcommand.eq_ignore_ascii_case(b"LATEST") {
            if arguments.len() != 2 {
                latency_syntax_error(subcommand, output);
                return true;
            }
            let Ok(state) = self.latency.read() else {
                super::internal_error(output);
                return true;
            };
            let mut events: Vec<&&'static str> = state.series.keys().collect();
            events.sort_unstable();
            write_array_len(events.len(), output);
            for event in events {
                let Some(series) = state.series.get(*event) else {
                    continue;
                };
                write_array_len(4, output);
                encode_bulk(Some(event.as_bytes()), output);
                let (timestamp, latest) = series.samples.back().copied().unwrap_or((0, 0));
                super::integer(timestamp, output);
                super::integer(i64::try_from(latest).unwrap_or(i64::MAX), output);
                super::integer(i64::try_from(series.max).unwrap_or(i64::MAX), output);
            }
        } else if subcommand.eq_ignore_ascii_case(b"HISTORY") {
            if arguments.len() != 3 {
                latency_syntax_error(subcommand, output);
                return true;
            }
            let Ok(state) = self.latency.read() else {
                super::internal_error(output);
                return true;
            };
            let samples = state
                .series
                .iter()
                .find(|(event, _)| event.as_bytes().eq_ignore_ascii_case(arguments[2]))
                .map(|(_, series)| &series.samples);
            write_array_len(samples.map(VecDeque::len).unwrap_or(0), output);
            if let Some(samples) = samples {
                for (timestamp, latency) in samples {
                    write_array_len(2, output);
                    super::integer(*timestamp, output);
                    super::integer(i64::try_from(*latency).unwrap_or(i64::MAX), output);
                }
            }
        } else if subcommand.eq_ignore_ascii_case(b"RESET") {
            let Ok(mut state) = self.latency.write() else {
                super::internal_error(output);
                return true;
            };
            let reset = if arguments.len() == 2 {
                let count = state.series.len();
                state.series.clear();
                count
            } else {
                let mut reset = 0;
                for event in &arguments[2..] {
                    let known = state
                        .series
                        .keys()
                        .find(|known| known.as_bytes().eq_ignore_ascii_case(event))
                        .copied();
                    if let Some(known) = known
                        && state.series.remove(known).is_some()
                    {
                        reset += 1;
                    }
                }
                reset
            };
            super::integer(i64::try_from(reset).unwrap_or(i64::MAX), output);
        } else if subcommand.eq_ignore_ascii_case(b"DOCTOR") {
            if arguments.len() != 2 {
                latency_syntax_error(subcommand, output);
                return true;
            }
            let report = self.latency_report();
            encode_bulk(Some(report.as_bytes()), output);
        } else if subcommand.eq_ignore_ascii_case(b"HELP") {
            if arguments.len() != 2 {
                latency_syntax_error(subcommand, output);
                return true;
            }
            const HELP: &[&[u8]] = &[
                b"DOCTOR",
                b"    Return a human readable latency analysis report.",
                b"GRAPH <event>",
                b"    Return an ASCII latency graph for the <event> class.",
                b"HISTORY <event>",
                b"    Return time-latency samples for the <event> class.",
                b"HISTOGRAM [<command> ...]",
                b"    Return per-command latency buckets in microseconds. Requires",
                b"    commandstats-enabled; this is the same bounded logarithmic",
                b"    histogram as INFO latencystats, not an exact HDR histogram.",
                b"LATEST",
                b"    Return the latest latency samples for all events.",
                b"RESET [<event> ...]",
                b"    Reset latency data of one or more <event> classes.",
                b"    (default: reset all data for all event classes)",
            ];
            write_array_len(HELP.len(), output);
            for line in HELP {
                encode_bulk(Some(line), output);
            }
        } else if subcommand.eq_ignore_ascii_case(b"GRAPH") {
            if arguments.len() != 3 {
                latency_syntax_error(subcommand, output);
                return true;
            }
            // Take one bounded snapshot under the lock, then render outside it.
            let snapshot = {
                let Ok(state) = self.latency.read() else {
                    super::internal_error(output);
                    return true;
                };
                state
                    .series
                    .iter()
                    .find(|(event, _)| event.as_bytes().eq_ignore_ascii_case(arguments[2]))
                    .map(|(event, series)| {
                        (
                            *event,
                            series.max,
                            series.samples.iter().copied().collect::<Vec<_>>(),
                        )
                    })
            };
            let Some((event, all_time_max, samples)) = snapshot else {
                write_graph_missing_event(arguments[2], output);
                return true;
            };
            let now_seconds = self.clock.now_ms().div_euclid(1000);
            let graph = render_latency_graph(event, all_time_max, &samples, now_seconds);
            encode_bulk(Some(graph.as_bytes()), output);
        } else if subcommand.eq_ignore_ascii_case(b"HISTOGRAM") {
            // Optional command filters; unknown names simply match nothing.
            let histograms = self.latency_histograms(&arguments[2..]);
            write_array_len(histograms.len().saturating_mul(2), output);
            for histogram in &histograms {
                encode_bulk(Some(histogram.name.as_bytes()), output);
                write_array_len(4, output);
                encode_bulk(Some(b"calls"), output);
                super::integer(i64::try_from(histogram.calls).unwrap_or(i64::MAX), output);
                encode_bulk(Some(b"histogram_usec"), output);
                write_array_len(histogram.buckets.len().saturating_mul(2), output);
                for (upper, count) in &histogram.buckets {
                    super::integer(i64::try_from(*upper).unwrap_or(i64::MAX), output);
                    super::integer(i64::try_from(*count).unwrap_or(i64::MAX), output);
                }
            }
        } else {
            latency_syntax_error(subcommand, output);
        }
        true
    }

    fn latency_report(&self) -> String {
        let threshold = self.latency_threshold_ms();
        if threshold == 0 {
            return "Latency monitoring is disabled in this server.\n\
                    Use CONFIG SET latency-monitor-threshold <milliseconds> to enable it.\n\
                    Only command and expire-cycle events are measured; fork, AOF, \
                    eviction-cycle and replication latency are not available.\n"
                .to_string();
        }
        let Ok(state) = self.latency.read() else {
            return "Latency data is temporarily unavailable.\n".to_string();
        };
        if state.series.is_empty() {
            return format!(
                "Latency monitoring is enabled at {threshold} ms, but no measured event \
                 has reached the threshold.\nMonitored events: command, expire-cycle.\n"
            );
        }
        let mut events: Vec<&&'static str> = state.series.keys().collect();
        events.sort_unstable();
        let mut report = format!(
            "Latency monitoring threshold: {threshold} ms\n\
             Measured events:\n"
        );
        for event in events {
            if let Some(series) = state.series.get(*event) {
                let (_, latest) = series.samples.back().copied().unwrap_or((0, 0));
                report.push_str(&format!(
                    "  {event}: samples={} latest={latest} ms max={} ms\n",
                    series.samples.len(),
                    series.max
                ));
            }
        }
        report.push_str(
            "Advice: inspect the affected command or expiry cycle directly.\n\
             Only command and expire-cycle events are measured; fork, AOF, \
             eviction-cycle and replication latency are not available.\n",
        );
        report
    }
}

fn write_array_len(length: usize, output: &mut Vec<u8>) {
    use std::io::Write;
    let _ = write!(output, "*{length}\r\n");
}

fn latency_syntax_error(subcommand: &[u8], output: &mut Vec<u8>) {
    output.extend_from_slice(b"-ERR unknown subcommand or wrong number of arguments for '");
    for byte in subcommand.iter().take(128) {
        output.push(if matches!(*byte, b'\r' | b'\n') {
            b' '
        } else {
            *byte
        });
    }
    output.extend_from_slice(b"'. Try LATENCY HELP.\r\n");
}

fn write_graph_missing_event(event: &[u8], output: &mut Vec<u8>) {
    output.extend_from_slice(b"-ERR No samples available for event '");
    for byte in event.iter().take(128) {
        output.push(if matches!(*byte, b'\r' | b'\n') {
            b' '
        } else {
            *byte
        });
    }
    output.extend_from_slice(b"'\r\n");
}

const GRAPH_COLUMNS: usize = 80;
const GRAPH_ROWS: usize = 4;
const GRAPH_CHARS_PER_ROW: usize = 3;
const GRAPH_FILL: &[u8; 3] = b"_o#";
const GRAPH_LABEL_MARGIN_TOP: usize = 1;

fn latency_graph_label(timestamp: i64, now_seconds: i64) -> String {
    let elapsed = now_seconds.saturating_sub(timestamp);
    if elapsed < 60 {
        format!("{elapsed}s")
    } else if elapsed < 3_600 {
        format!("{}m", elapsed / 60)
    } else if elapsed < 86_400 {
        format!("{}h", elapsed / 3_600)
    } else {
        format!("{}d", elapsed / 86_400)
    }
}

/// Render the pinned Redis/Valkey `LATENCY GRAPH` sparkline layout from one
/// bounded sample snapshot. Values are integer milliseconds; the header reports
/// the observed high/low for this window and the caller's all-time high.
fn render_latency_graph(
    event: &str,
    all_time_max: u64,
    samples: &[(i64, u64)],
    now_seconds: i64,
) -> String {
    let low = samples.iter().map(|&(_, value)| value).min().unwrap_or(0);
    let high = samples.iter().map(|&(_, value)| value).max().unwrap_or(0);
    let mut graph =
        format!("{event} - high {high} ms, low {low} ms (all time high {all_time_max} ms)\n");
    graph.push_str(&"-".repeat(GRAPH_COLUMNS));
    graph.push('\n');
    if samples.is_empty() {
        return graph;
    }
    let labels: Vec<String> = samples
        .iter()
        .map(|&(timestamp, _)| latency_graph_label(timestamp, now_seconds))
        .collect();
    let steps = GRAPH_CHARS_PER_ROW * GRAPH_ROWS;
    let relmax = u128::from(high.saturating_sub(low)).max(1);
    let mut chunk = 0;
    while chunk < samples.len() {
        let len = (samples.len() - chunk).min(GRAPH_COLUMNS);
        if chunk != 0 {
            graph.push('\n');
        }
        let mut row = 0usize;
        loop {
            let mut line = vec![b' '; len];
            let mut any = false;
            for (offset, slot) in line.iter_mut().enumerate().take(len) {
                let index = chunk + offset;
                let relval = u128::from(samples[index].1.saturating_sub(low));
                let step = usize::try_from(relval.saturating_mul(steps as u128) / relmax)
                    .unwrap_or(steps - 1)
                    .min(steps - 1);
                if row < GRAPH_ROWS {
                    any = true;
                    let base = (GRAPH_ROWS - row - 1) * GRAPH_CHARS_PER_ROW;
                    if step >= base {
                        let char_index = step - base;
                        if char_index < GRAPH_CHARS_PER_ROW {
                            *slot = GRAPH_FILL[char_index];
                        } else {
                            *slot = b'|';
                        }
                    }
                } else if row - GRAPH_ROWS < GRAPH_LABEL_MARGIN_TOP {
                    any = true;
                    break;
                } else {
                    let label_char = row - GRAPH_ROWS - GRAPH_LABEL_MARGIN_TOP;
                    let label = labels[index].as_bytes();
                    if label_char < label.len() {
                        any = true;
                        *slot = label[label_char];
                    }
                }
            }
            if !any {
                break;
            }
            graph.push_str(&String::from_utf8_lossy(&line));
            graph.push('\n');
            row += 1;
        }
        chunk += len;
    }
    graph
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_are_thresholded_bounded_and_report_latest_and_max() {
        let store = ShardExecutor::new(1024);
        assert!(!store.latency_enabled());
        store.record_latency(COMMAND_EVENT, Duration::from_millis(5));
        assert_eq!(store.latency.read().unwrap().series.len(), 0);

        store.set_latency_threshold_ms(2);
        store.record_latency(COMMAND_EVENT, Duration::from_millis(1));
        store.record_latency(COMMAND_EVENT, Duration::from_millis(3));
        store.record_latency(COMMAND_EVENT, Duration::from_millis(8));
        store.record_latency(EXPIRE_EVENT, Duration::from_millis(4));
        {
            let state = store.latency.read().unwrap();
            let command = &state.series[COMMAND_EVENT];
            assert_eq!(command.samples.len(), 2);
            assert_eq!(
                command.samples.back().copied().map(|sample| sample.1),
                Some(8)
            );
            assert_eq!(command.max, 8);
            assert_eq!(state.series[EXPIRE_EVENT].max, 4);
        }

        store.set_latency_threshold_ms(1);
        for _ in 0..MAX_SAMPLES + 5 {
            store.record_latency(COMMAND_EVENT, Duration::from_millis(1));
        }
        assert_eq!(
            store.latency.read().unwrap().series[COMMAND_EVENT]
                .samples
                .len(),
            MAX_SAMPLES
        );

        let mut output = Vec::new();
        assert!(store.execute_latency(&[b"LATENCY", b"RESET", b"command"], &mut output));
        assert_eq!(output, b":1\r\n");
        let mut output = Vec::new();
        assert!(store.execute_latency(&[b"LATENCY", b"RESET"], &mut output));
        assert_eq!(output, b":1\r\n");
        assert_eq!(store.latency.read().unwrap().series.len(), 0);
    }

    #[test]
    fn histogram_is_disabled_empty_and_filtered() {
        let store = ShardExecutor::new(1024);
        let mut output = Vec::new();
        assert!(store.execute_latency(&[b"LATENCY", b"HISTOGRAM"], &mut output));
        assert_eq!(output, b"*0\r\n");

        store.set_commandstats_enabled(true);
        // Zero microseconds lands in bucket 0, whose upper bound is 0; three
        // microseconds lands in bucket 2 (`2^1..=2^2-1`), upper bound 3.
        store.record_command_stats(Some(b"SET"), Duration::from_micros(0), b"+OK\r\n");
        store.record_command_stats(Some(b"SET"), Duration::from_micros(3), b"+OK\r\n");

        let mut output = Vec::new();
        assert!(store.execute_latency(&[b"LATENCY", b"HISTOGRAM"], &mut output));
        assert_eq!(
            output,
            b"*2\r\n$3\r\nset\r\n*4\r\n$5\r\ncalls\r\n:2\r\n$14\r\nhistogram_usec\r\n*4\r\n:0\r\n:1\r\n:3\r\n:1\r\n"
        );

        let mut output = Vec::new();
        assert!(store.execute_latency(&[b"LATENCY", b"HISTOGRAM", b"SET"], &mut output));
        assert!(output.starts_with(b"*2\r\n$3\r\nset\r\n"));
        let mut output = Vec::new();
        assert!(store.execute_latency(&[b"LATENCY", b"HISTOGRAM", b"get"], &mut output));
        assert_eq!(output, b"*0\r\n");

        // Disabling stops recording but keeps already-observed buckets; the
        // next enable starts from fresh counters, like `INFO latencystats`.
        store.set_commandstats_enabled(false);
        store.record_command_stats(Some(b"SET"), Duration::from_micros(64), b"+OK\r\n");
        let mut output = Vec::new();
        assert!(store.execute_latency(&[b"LATENCY", b"HISTOGRAM"], &mut output));
        assert_eq!(
            output,
            b"*2\r\n$3\r\nset\r\n*4\r\n$5\r\ncalls\r\n:2\r\n$14\r\nhistogram_usec\r\n*4\r\n:0\r\n:1\r\n:3\r\n:1\r\n"
        );
        store.set_commandstats_enabled(true);
        let mut output = Vec::new();
        assert!(store.execute_latency(&[b"LATENCY", b"HISTOGRAM"], &mut output));
        assert_eq!(output, b"*0\r\n");

        let mut output = Vec::new();
        assert!(store.execute_latency(&[b"LATENCY", b"HELP"], &mut output));
        assert!(
            output
                .windows(b"HISTOGRAM [<command> ...]".len())
                .any(|window| window == b"HISTOGRAM [<command> ...]")
        );
    }

    #[test]
    fn history_and_latest_use_resp2_shapes() {
        let store = ShardExecutor::new(1024);
        store.set_latency_threshold_ms(1);
        store.record_latency(COMMAND_EVENT, Duration::from_millis(2));
        let mut output = Vec::new();
        assert!(store.execute_latency(&[b"LATENCY", b"HISTORY", b"COMMAND"], &mut output));
        assert!(output.starts_with(b"*1\r\n*2\r\n"));
        let mut output = Vec::new();
        assert!(store.execute_latency(&[b"LATENCY", b"LATEST"], &mut output));
        assert!(output.starts_with(b"*1\r\n*4\r\n$7\r\ncommand\r\n"));
        let mut output = Vec::new();
        assert!(store.execute_latency(&[b"LATENCY", b"HISTORY", b"unknown"], &mut output));
        assert_eq!(output, b"*0\r\n");
    }

    #[test]
    fn graph_fixtures_cover_single_flat_sparse_extreme_and_chunked_samples() {
        let single = render_latency_graph("command", 10, &[(1_000, 10)], 1_000);
        let expected = format!(
            "command - high 10 ms, low 10 ms (all time high 10 ms)\n{}\n \n \n \n_\n \n0\ns\n",
            "-".repeat(80)
        );
        assert_eq!(single, expected);

        let flat = render_latency_graph("expire-cycle", 5, &[(1_000, 5), (1_000, 5)], 1_000);
        assert!(flat.starts_with("expire-cycle - high 5 ms, low 5 ms (all time high 5 ms)\n"));
        assert!(flat.contains(&format!("{}\n  \n  \n  \n__\n  \n00\nss\n", "-".repeat(80))));

        // Sparse timestamps produce hour/day labels and shorter labels are
        // padded with spaces, never invented samples.
        let sparse =
            render_latency_graph("command", 4_000, &[(1_000, 10), (90_000, 4_000)], 100_000);
        let sparse_lines: Vec<&str> = sparse.lines().collect();
        assert!(sparse_lines.contains(&"12"), "{sparse:?}");
        assert!(sparse_lines.contains(&"dh"), "{sparse:?}");
        let long_ago = render_latency_graph("command", 7, &[(0, 7)], 86_400);
        assert!(long_ago.ends_with("1\nd\n"), "{long_ago:?}");

        // u64::MAX duration must not overflow the step calculation.
        let extreme = render_latency_graph("command", u64::MAX, &[(0, 0), (1, u64::MAX)], 10);
        assert!(extreme.starts_with(
            "command - high 18446744073709551615 ms, low 0 ms (all time high 18446744073709551615 ms)\n"
        ));
        assert!(extreme.contains('|'));
        assert!(extreme.len() < 2_000);

        // More than 80 samples split into bounded chunks with a blank separator.
        let samples: Vec<(i64, u64)> = (0..81).map(|index| (1_000, index)).collect();
        let chunked = render_latency_graph("command", 80, &samples, 1_000);
        assert!(chunked.contains("\n\n"));
        let lines: Vec<&str> = chunked.lines().collect();
        assert!(lines.iter().skip(2).any(|line| line.len() >= 2));
        assert!(chunked.len() < 4_000);
    }

    #[test]
    fn graph_subcommand_errors_and_help_reflect_measured_series() {
        let store = ShardExecutor::new(1024);
        let mut output = Vec::new();
        assert!(store.execute_latency(&[b"LATENCY", b"GRAPH"], &mut output));
        assert_eq!(
            output,
            b"-ERR unknown subcommand or wrong number of arguments for 'GRAPH'. Try LATENCY HELP.\r\n"
        );
        let mut output = Vec::new();
        assert!(store.execute_latency(&[b"LATENCY", b"GRAPH", b"command"], &mut output));
        assert_eq!(output, b"-ERR No samples available for event 'command'\r\n");
        store.set_latency_threshold_ms(1);
        store.record_latency(COMMAND_EVENT, Duration::from_millis(3));
        let mut output = Vec::new();
        assert!(store.execute_latency(&[b"LATENCY", b"GRAPH", b"COMMAND"], &mut output));
        assert!(output.starts_with(b"$"));
        assert!(
            output
                .windows(b"command - high 3 ms, low 3 ms".len())
                .any(|window| window == b"command - high 3 ms, low 3 ms")
        );
        let mut output = Vec::new();
        assert!(store.execute_latency(&[b"LATENCY", b"GRAPH", b"unknown"], &mut output));
        assert_eq!(output, b"-ERR No samples available for event 'unknown'\r\n");
        let mut output = Vec::new();
        assert!(store.execute_latency(&[b"LATENCY", b"GRAPH", b"command", b"extra"], &mut output));
        assert_eq!(
            output,
            b"-ERR unknown subcommand or wrong number of arguments for 'GRAPH'. Try LATENCY HELP.\r\n"
        );
        let mut output = Vec::new();
        assert!(store.execute_latency(&[b"LATENCY", b"HELP"], &mut output));
        assert!(
            output
                .windows(b"GRAPH <event>".len())
                .any(|window| window == b"GRAPH <event>")
        );
    }
}
