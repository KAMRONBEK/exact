//! The names, slots and frames that a scope gives to the script inside it.
use super::*;

impl Scope {
    pub(crate) fn with_command_args(&self, args: exact_plan::ArgsRange) -> Self {
        Self {
            command_args: Some(args),
            ..self.clone()
        }
    }
    /// The name the next frame binds its item or match value to.
    pub fn next(&self, joined: bool) -> String {
        match self.visible_frames().len() {
            n if n == 0 || joined => "v".into(),
            n => format!("v{n}"),
        }
    }
    /// The scope inside a row or arm binding `value` and `index`, by name;
    /// `failure` when the value is a resource's failure record.
    pub fn with(&self, value: Option<String>, index: Option<String>, failure: bool) -> Scope {
        debug_assert_eq!(self.shift, 0);
        let mut inner = self.clone();
        inner.root_text = false;
        inner.frames.push((value, index, failure, None));
        inner
    }
    pub fn in_region(mut self, region: u32) -> Self {
        self.frames.last_mut().expect("a region adds a frame").3 = Some(region);
        self
    }
    pub(crate) fn owner(&self, plan: &Plan, owner: Option<exact_plan::ArmsId>) -> Checked<Self> {
        let frames = plan
            .owner_frames(self.visible_frames(), owner, |f| f.3)
            .ok_or("derive owner is outside its lexical scope")?;
        Ok(Self {
            shift: (self.frames.len() - frames.len()) as u32,
            timer_clock: false,
            ..self.clone()
        })
    }
    pub(crate) fn slot(&self, plan: &Plan, id: u32, index: usize) -> String {
        if let Some(visit) = self
            .visit
            .filter(|_| plan.slots[id as usize].owner.is_some())
        {
            format!("visitSlot({index},{visit})")
        } else if (self.instances || self.component_def.is_some()) && plan.instance_value(id) {
            if self.flat || self.component_def.is_some() {
                format!("(routeLocal({index},k).value)")
            } else {
                format!("routeLocal({index},k).value")
            }
        } else {
            format!("s{index}")
        }
    }
    pub(crate) fn shift(&self) -> u32 {
        self.shift
    }
    pub(crate) fn values(&self, plan: &Plan) -> Vec<String> {
        self.visible_frames()
            .iter()
            .enumerate()
            .flat_map(|(i, (value, index, ..))| {
                if self.uses_route_frames(plan) {
                    let at = self.frames.len() - 1 - i;
                    let mut values = vec![format!("items[{at}]")];
                    if crate::expr::indexed(plan) {
                        values.push(format!("indices[{at}]"));
                    }
                    values
                } else {
                    value.iter().chain(index.iter()).cloned().collect()
                }
            })
            .collect()
    }
    /// Component factories bind row arguments by name, including on a routed page.
    pub(crate) fn uses_route_frames(&self, plan: &Plan) -> bool {
        self.component_def.is_none() && crate::routes::joined(plan)
    }
    pub(super) fn visible_frames(&self) -> &[Frame] {
        &self.frames[..self.frames.len() - self.shift as usize]
    }
    pub(super) fn frame(&self, depth: u64) -> Option<&Frame> {
        self.visible_frames().iter().rev().nth(depth as usize)
    }
}
