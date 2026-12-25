use super::api::windows_sys::Win32::System::Threading::GetCurrentProcessId;
use super::api::{
    BeatsArgs, Context, HoldArgs, Operations, ReadArgs, Reading, Sender, TurnsArgs, UnitArgs,
};

#[derive(Default)]
pub struct Provider;

impl Operations for Provider {
    fn read(&mut self, _: &Context, args: ReadArgs) -> Result<Reading, String> {
        let process = unsafe { GetCurrentProcessId() };
        Ok(Reading {
            process: process.into(),
            label: args.label,
        })
    }

    fn hold(&mut self, context: &Context, _: HoldArgs) -> Result<bool, String> {
        while !context.cancelled() {
            std::thread::park_timeout(std::time::Duration::from_millis(10));
        }
        Ok(true)
    }

    fn unit(&mut self, _: &Context, args: UnitArgs) -> Result<String, String> {
        Ok(format!("{} m", args.count))
    }

    fn beats(&mut self, _: &Context, args: BeatsArgs, sender: Sender<f64>) -> Result<(), String> {
        (1..=args.last as u32).try_for_each(|value| sender.send(value.into()))
    }

    fn turns(&mut self, _: &Context, _: TurnsArgs, sender: Sender<Reading>) -> Result<(), String> {
        std::thread::spawn(move || {
            let process = unsafe { GetCurrentProcessId() };
            let mut turn = 0u32;
            let reading = |turn: u32| Reading {
                process: process.into(),
                label: format!("Turn {turn}"),
            };
            while sender.send(reading(turn)).is_ok() {
                turn = turn.wrapping_add(1);
            }
        });
        Ok(())
    }
}
