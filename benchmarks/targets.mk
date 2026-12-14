# Current stable releases checked against upstream release APIs when bootstrapped.
# Update version and SHA-256 together; keep old result metadata for comparison.
# Archives are optional benchmark tools, not application dependencies.
REDIS_VERSION := 8.12.2
REDIS_SHA256 := b38d5d37bd6de9310070efa6575af9198b3cbbe89c1f4ebd38661767f0654d55
VALKEY_VERSION := 9.2.2
VALKEY_SHA256 := 3f9c5968701a17f16497f77396e2d1ea658c65533a455a0584d7d93fb6c072c8
# Optional same-setup CI comparison target, not an application dependency.
# BSL 1.1 permits non-production use; the workflow downloads the official
# x86_64 release and leaves the binary out of tracked source and artifacts.
DRAGONFLY_VERSION := 2.2.0
DRAGONFLY_SHA256 := 532f86e3a6b6ba87bad41a2600640f7b589d627200a074a26da6da558bec11d8
DRAGONFLY_URL := https://github.com/dragonflydb/dragonfly/releases/download/v$(DRAGONFLY_VERSION)/dragonfly-x86_64.tar.gz
