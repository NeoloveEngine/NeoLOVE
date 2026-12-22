//! Indexed, generation-checked handles shared by the in-process language VMs.
//! IDs fit exactly in a JavaScript number; no addresses cross the VM boundary.
const NONE: u32 = u32::MAX;
const MAX_GENERATION: u32 = (1 << 21) - 1;
const MAX_ID: u64 = (1 << 53) - 1;

struct Slot<T> {
    value: Option<T>,
    generation: u32,
    next_free: u32,
}

pub(crate) struct Handles<T> {
    slots: Vec<Slot<T>>,
    free: u32,
    len: usize,
}

impl<T> Default for Handles<T> {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            free: NONE,
            len: 0,
        }
    }
}

impl<T> Handles<T> {
    pub(crate) fn insert(&mut self, value: T) -> Result<u64, T> {
        let index = if self.free != NONE {
            let index = self.free;
            let slot = &mut self.slots[index as usize];
            self.free = slot.next_free;
            slot.value = Some(value);
            index
        } else {
            if self.slots.len() >= NONE as usize {
                return Err(value);
            }
            let index = self.slots.len() as u32;
            self.slots.push(Slot {
                value: Some(value),
                generation: 0,
                next_free: NONE,
            });
            index
        };
        self.len += 1;
        Ok(((self.slots[index as usize].generation as u64) << 32) | (index as u64 + 1))
    }

    fn decode(id: u64) -> Option<(usize, u32)> {
        if id > MAX_ID {
            return None;
        }
        Some(((id as u32).checked_sub(1)? as usize, (id >> 32) as u32))
    }

    pub(crate) fn get(&self, id: &u64) -> Option<&T> {
        let (index, generation) = Self::decode(*id)?;
        let slot = self.slots.get(index)?;
        if slot.generation != generation {
            return None;
        }
        slot.value.as_ref()
    }

    pub(crate) fn get_mut(&mut self, id: &u64) -> Option<&mut T> {
        let (index, generation) = Self::decode(*id)?;
        let slot = self.slots.get_mut(index)?;
        if slot.generation != generation {
            return None;
        }
        slot.value.as_mut()
    }

    pub(crate) fn remove(&mut self, id: &u64) -> Option<T> {
        let (index, generation) = Self::decode(*id)?;
        let slot = self.slots.get_mut(index)?;
        if slot.generation != generation {
            return None;
        }
        let value = slot.value.take()?;
        self.len -= 1;
        // Retire rather than wrap a slot's generation. A stale ID must never
        // become valid again, even after a long-running game's handle churn.
        if slot.generation < MAX_GENERATION {
            slot.generation += 1;
            slot.next_free = self.free;
            self.free = index as u32;
        }
        Some(value)
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.len
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reusing_a_slot_never_revives_a_stale_id() {
        let mut handles = Handles::default();
        let first = handles.insert("first").unwrap();
        assert_eq!(handles.remove(&first), Some("first"));
        let second = handles.insert("second").unwrap();
        assert_ne!(first, second);
        assert_eq!(handles.get(&first), None);
        assert_eq!(handles.get_mut(&first), None);
        assert_eq!(handles.remove(&first), None);
        assert_eq!(handles.get(&second), Some(&"second"));
        assert_eq!(handles.len(), 1);
        for invalid in [0, 1 << 32, MAX_ID + 1, u64::MAX] {
            assert_eq!(handles.get(&invalid), None);
            assert_eq!(handles.remove(&invalid), None);
        }
    }

    #[test]
    fn churn_reuses_storage_and_all_ids_survive_a_javascript_number_round_trip() {
        let mut handles = Handles::default();
        for value in 0..100_000 {
            let id = handles.insert(value).unwrap();
            assert_eq!((id as f64) as u64, id);
            assert_eq!(handles.remove(&id), Some(value));
            assert_eq!(handles.remove(&id), None);
        }
        assert_eq!(handles.slots.len(), 1);
        assert_eq!(handles.len(), 0);
    }

    #[test]
    fn exhausted_generations_retire_without_wrapping_or_aliasing() {
        let mut handles = Handles::default();
        handles.insert(1).unwrap();
        handles.slots[0].generation = MAX_GENERATION - 1;
        let previous = ((MAX_GENERATION as u64 - 1) << 32) | 1;
        assert_eq!(handles.remove(&previous), Some(1));
        let last = handles.insert(2).unwrap();
        assert_eq!((last as f64) as u64, last);
        assert_eq!(handles.remove(&last), Some(2));
        let next = handles.insert(3).unwrap();
        assert_eq!(handles.slots.len(), 2);
        assert_eq!(handles.get(&previous), None);
        assert_eq!(handles.get(&last), None);
        assert_eq!(handles.get(&next), Some(&3));
    }
}
