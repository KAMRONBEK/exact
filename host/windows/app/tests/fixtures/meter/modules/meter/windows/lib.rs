use super::api::windows_sys::Win32::System::Threading::GetCurrentProcessId;
use super::api::{Context, HoldArgs, Operations, ReadArgs, Reading, UnitArgs};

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
}
