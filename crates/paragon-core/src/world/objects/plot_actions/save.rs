use super::PlotActions;

impl PlotActions {
    /// `ArmyInfo::ReadFromSave` (0x006FD0B0): one action as its saved struct gives it. The state (0x41CD, 0 where
    /// absent) and the count (0x41CE, 0 where absent) are stored as they are (0x006FD0F0, 0x006FD10C), none of
    /// [`Self::set_state`]'s work done: no Updated flag from the state, no slot of the shown list touched. The Updated
    /// flag is set to the saved byte only where the struct has the field (0x41CF, HasField at 0x006FD10E, the setter at
    /// 0x006FD144); `None` leaves it.
    pub fn read_from_save(&mut self, id: i32, state: i32, count: i32, updated: Option<bool>) {
        self.states.insert(id, state);
        self.counts.insert(id, count);
        match updated {
            Some(true) => {
                self.updated.insert(id);
            }
            Some(false) => {
                self.updated.remove(&id);
            }
            None => {}
        }
    }

    /// The actions as `ArmyControl::WriteToSave` (0x006FCAE0) writes them to the list 0x41CB: every action of the list,
    /// in its order (the loop over +0x58 from 0x006FCB2F), each as `ArmyInfo::WriteToSave` (0x006FC680) lays it down,
    /// `[id, state, count, updated]` (0x41CC to 0x41CF): an action no script has touched too, with the constructor's
    /// state 0, count [`super::ARMY_INFO_DEFAULT_COUNT`] and no Updated (`ArmyInfo::ArmyInfo` 0x006FCBD0).
    pub fn saved_army_infos(&self) -> Vec<[i32; 4]> {
        self.table
            .iter()
            .map(|&(id, _)| {
                [
                    id,
                    self.stored_state(id),
                    self.stored_count(id),
                    i32::from(self.updated.contains(&id)),
                ]
            })
            .collect()
    }

    /// `ArmyControl::ReadFromSave` (0x006FDCF0): the control as the save's struct gives it, over the action list
    /// [`Self::load_army_infos_from_gda`] made. Each saved action `[id, state, count, updated]` (the list 0x41CB, its
    /// id 0x41CC) is read into the action of that id ([`Self::read_from_save`], CALL 0x006FDD94) where the list has one
    /// ([`Self::find_army_info_by_id`], 0x006FCA50 through its thunk at 0x006FDD84, null skipped at 0x006FDD8B); one
    /// the list lacks is passed by. Then Enabled is the saved byte (0x41C9, `SETNZ` at 0x006FDDC0 into +0x94 at
    /// 0x006FDDD6), and SetPlotActionSet is called with the saved set (0x41CA, CALL 0x006FDDE7, [`Self::set_set`]),
    /// which builds the shown list from the states just read. Both words were written as 16 bits (`SetUInt16` in
    /// `WriteToSave` 0x006FCAE0) and are read as a byte (`GetUInt8`, the set's `movzx eax, al` at 0x006FDDE1): a set
    /// above 255 comes back as its low byte, which no shipped set is.
    pub fn army_control_read_from_save(&mut self, actions: &[[i32; 4]], enabled: bool, set: i32) {
        for &[id, state, count, updated] in actions {
            if self.find_army_info_by_id(id).is_some() {
                self.read_from_save(id, state, count, Some(updated != 0));
            }
        }
        self.enabled = enabled;
        self.set_set(i32::from(set as u8));
    }
}
