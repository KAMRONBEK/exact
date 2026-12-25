use super::api::windows_sys::Win32::System::Threading::GetCurrentProcessId;
use super::api::{
    BeatsArgs, Context, HoldArgs, Operations, ReadArgs, Reading, SaveArgs, Sender, TurnsArgs,
    UnitArgs,
};

/// A PNG of 8 by 8 pixels.
const STILL: &[u8] = b"\
    \x89\x50\x4e\x47\x0d\x0a\x1a\x0a\x00\x00\x00\x0d\x49\x48\x44\x52\x00\x00\x00\x08\x00\x00\
    \x00\x08\x01\x00\x00\x00\x00\xec\x74\x83\x26\x00\x00\x00\x0c\x49\x44\x41\x54\x78\xda\x63\
    \x58\xc5\x80\x02\x01\x2a\x90\x05\x51\xef\x2f\xb4\xb0\x00\x00\x00\x00\x49\x45\x4e\x44\xae\
    \x42\x60\x82";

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

    fn save(&mut self, context: &Context, _: SaveArgs) -> Result<String, String> {
        let folder = context.data_dir()?;
        let saved = std::fs::create_dir_all(folder);
        let saved = saved.and_then(|()| std::fs::write(folder.join("still.png"), STILL));
        saved.map_err(|e| e.to_string())?;
        Ok("app:/data/modules/meter/still.png".into())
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
