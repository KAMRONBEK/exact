use super::*;

impl PlanBuilder {
    /// Dispatch `action` after a fixed interval and repeat unless `once` is set.
    pub fn timer(&mut self, interval_ms: u32, action: ActionsId, once: bool) -> TimersId {
        self.timer_row(interval_ms, action, once, false)
    }

    /// Dispatch once per presented or virtual frame (LLP 1073).
    pub fn frame_timer(&mut self, action: ActionsId) -> TimersId {
        self.timer_row(0, action, false, true)
    }

    /// A keyed action queued after a committed change, without a time delay.
    pub fn change_task(&mut self, action: ActionsId) -> TimersId {
        let id = self.timer_row(0, action, true, false);
        self.plan.timers[id.0 as usize].change = true;
        id
    }

    fn timer_row(
        &mut self,
        interval_ms: u32,
        action: ActionsId,
        once: bool,
        frame: bool,
    ) -> TimersId {
        let always = self.constant(&Value::Bool(true));
        let name = self.str("");
        self.plan.timers.push(TimersRow {
            change: false,
            interval_ms,
            wait: 0,
            max_ms: 0,
            tolerance_ms: 0,
            action,
            once,
            frame,
            name,
            gated: false,
            gate: always,
            keyed: false,
            key: always,
        });
        TimersId(self.plan.timers.len() as u32 - 1)
    }

    /// Set the admission kind and optional waiting bound (LLP 1147).
    pub fn set_timer_wait(&mut self, timer: TimersId, wait: u8, max_ms: u32) {
        let row = &mut self.plan.timers[timer.0 as usize];
        row.wait = wait;
        row.max_ms = max_ms;
    }

    /// Allow the host to coalesce the wake within this many milliseconds.
    pub fn set_timer_tolerance(&mut self, timer: TimersId, tolerance_ms: u32) {
        self.plan.timers[timer.0 as usize].tolerance_ms = tolerance_ms;
    }

    /// A task's name, for the agent (LLP 1092 D10).
    pub fn set_timer_name(&mut self, timer: TimersId, name: &str) {
        self.plan.timers[timer.0 as usize].name = self.str(name);
    }

    /// Omit the gate or key to leave that input unset (LLP 1092 D7, D9).
    pub fn set_timer_gate(&mut self, timer: TimersId, gate: Option<Code>, key: Option<Code>) {
        let row = &mut self.plan.timers[timer.0 as usize];
        if let Some(gate) = gate {
            row.gated = true;
            row.gate = gate;
        }
        if let Some(key) = key {
            row.keyed = true;
            row.key = key;
        }
    }

    /// The delay of a gated or keyed one-shot, evaluated when the task arms.
    #[cfg(not(exact_literal_timers))]
    pub fn computed_after(&mut self, delay: Code, action: ActionsId) -> TimersId {
        let timer = self.timer(0, action, true);
        self.plan.timer_delays.push(TimerDelaysRow { timer, delay });
        timer
    }

    /// The timers `def` owns, one set per mounted instance (`LLP 1243.002` D1).
    pub fn component_def_timers(&mut self, def: ComponentDefsId, timers: TimersRange) {
        self.plan
            .component_def_timers
            .push(ComponentDefTimersRow { def, timers });
    }
}
