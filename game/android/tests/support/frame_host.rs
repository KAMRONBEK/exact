use exact_game_android::{AndroidClocks, AndroidSurfaceOps};
use exact_game_host::Refusal;
use exact_game_mount::Closure;
use exact_gpu_device::{Recorder, SurfaceId};

pub struct Clocks {
    pub monotonic: u64,
    pub boottime: u64,
}

impl AndroidClocks for Clocks {
    fn monotonic_ns(&self) -> u64 {
        self.monotonic
    }

    fn boottime_ns(&self) -> u64 {
        self.boottime
    }
}

pub struct NoWindow;

impl AndroidSurfaceOps<Recorder> for NoWindow {
    type Window = ();

    fn attach(&mut self, _: &mut Recorder, _: &(), _: [u32; 2]) -> Result<SurfaceId, Refusal> {
        unreachable!()
    }

    fn resize(&mut self, _: &mut Recorder, _: [u32; 2]) -> Result<(), Refusal> {
        unreachable!()
    }

    fn fits(&mut self, _: &mut Recorder, _: [u32; 2]) -> bool {
        unreachable!()
    }

    fn detach(&mut self, _: &mut Recorder) -> Result<Closure, Refusal> {
        unreachable!()
    }

    fn close_lost(&mut self, _: &mut Recorder) {
        unreachable!()
    }
}
