use mlua::RegistryKey;

pub type EntityId = usize;

/// Entities by id. Ids are small sequential numbers, so mixing them once is
/// enough, and every entity is looked up several times a frame.
pub type EntityMap =
    std::collections::HashMap<EntityId, Entity, std::hash::BuildHasherDefault<IdHasher>>;

/// Hashes integers, such as an id or an address, quickly. Not for untrusted input.
#[derive(Default)]
pub struct IdHasher(u64);

impl std::hash::Hasher for IdHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.write_usize(usize::from(*byte));
        }
    }
    fn write_u64(&mut self, value: u64) {
        let mixed = (self.0 ^ value).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        self.0 = mixed ^ (mixed >> 32);
    }
    fn write_u8(&mut self, value: u8) {
        self.write_u64(u64::from(value));
    }
    fn write_u32(&mut self, value: u32) {
        self.write_u64(u64::from(value));
    }
    fn write_usize(&mut self, value: usize) {
        self.write_u64(value as u64);
    }
    fn write_isize(&mut self, value: isize) {
        self.write_u64(value as u64);
    }
}

pub struct Entity {
    pub id: EntityId,
    pub luau_key: RegistryKey,
    /// Address of its table, which `luau_key` keeps alive.
    address: usize,
}

impl Entity {
    pub fn new(lua: &mlua::Lua, id: EntityId, table: &mlua::Table) -> mlua::Result<Self> {
        Ok(Self {
            id,
            luau_key: lua.create_registry_value(table)?,
            address: table.to_pointer() as usize,
        })
    }

    /// The entity's table, to be read before any Lua code runs.
    pub(crate) fn table(&self) -> crate::raw_table::RawTable<'_> {
        // SAFETY: the registry keeps the table alive as long as `self`.
        unsafe { crate::raw_table::RawTable::from_address(self.address) }
    }
}
