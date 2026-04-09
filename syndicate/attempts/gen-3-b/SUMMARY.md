Variant B: removed ALL nightly features. Redesigned IntoOwned (self: RefOwn to this: RefOwn), replaced ! with Infallible (24 files), .into_ok() with .unwrap() (15 calls). Zero feature flags remain.
