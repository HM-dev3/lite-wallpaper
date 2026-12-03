#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct ResourceIdentity {
    pub id: u64,
    pub generation: u64,
}
