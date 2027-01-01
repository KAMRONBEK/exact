//! The animated preview reserves a place that the app fills while the game runs
//! (LLP 1183.007 L6).
#![forbid(unsafe_code)]
use super::*;
use exact_game_hosted::{ModelReply, Models};
use exact_gpu_device::NoticeWake;
use std::sync::mpsc::TryRecvError;

pub(super) struct Places {
    models: Models,
    waiting: Vec<(u64, ModelReply)>,
    /// What the last answer lent to the host.
    pub(super) text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum Answer {
    /// `text` is the JSON list of `[name, seconds]` for each animation.
    Loaded = 1,
    Cleared,
    /// `text` is the reason.
    Refused,
}

impl Canvas {
    pub(super) fn preview(bundle: &[u8], digest: &str) -> Result<Self, String> {
        let gpu = VulkanDevice::for_readback(Capabilities::BASE_INSTANCE)?;
        let (world, uploads) =
            exact_game_animated_preview::hosted(gpu.capabilities(), false, Some(bundle))
                .map_err(reason)?;
        let mut world = world.with_bundle_sha256_hex(digest).map_err(reason)?;
        // The host draws every period, so no request has to wake it.
        let models = world
            .models(uploads, NoticeWake::default())
            .map_err(reason)?;
        let mut canvas = Self::mount(world, gpu)?;
        canvas.places = Some(Places {
            models,
            waiting: Vec::new(),
            text: String::new(),
        });
        Ok(canvas)
    }
}

impl Places {
    /// Fill the place, or empty it without a bundle. Each call gets one answer, after the frame
    /// that shows the change. A frame takes one request.
    pub(super) fn send(
        &mut self,
        id: u64,
        place: &str,
        bundle: Option<&[u8]>,
    ) -> Result<(), String> {
        let bundle = bundle.map(<[u8]>::to_vec);
        let reply = self.models.change_model(place, bundle).map_err(reason)?;
        self.waiting.push((id, reply));
        Ok(())
    }

    pub(super) fn answer(&mut self) -> Result<Option<(u64, Answer)>, String> {
        for at in 0..self.waiting.len() {
            let result = match self.waiting[at].1.try_recv() {
                Err(TryRecvError::Empty) => continue,
                Err(TryRecvError::Disconnected) => Err("The game closed.".into()),
                Ok(result) => result,
            };
            let (id, _) = self.waiting.remove(at);
            let (text, answer) = match result {
                Ok(Some(clips)) => {
                    let clips = serde_json::to_string(&clips).map_err(|e| e.to_string())?;
                    (clips, Answer::Loaded)
                }
                Ok(None) => (String::new(), Answer::Cleared),
                Err(why) => (why, Answer::Refused),
            };
            self.text = text;
            return Ok(Some((id, answer)));
        }
        Ok(None)
    }
}

#[cfg(test)]
#[path = "../../../asset-bake/tests/models/mod.rs"]
mod files;

#[cfg(test)]
#[path = "../../../asset-bake/tests/common/encode.rs"]
#[allow(dead_code)]
mod encode;

#[cfg(test)]
mod tests {
    use super::*;

    fn convert(glb: &[u8]) -> Vec<u8> {
        let model = exact_game_glb::convert(glb, "triangle.glb", 60, &Default::default());
        model.unwrap().bundle().unwrap()
    }

    /// A triangle with a picture that takes several frames to reach the device.
    fn painted() -> Vec<u8> {
        let texels: Vec<u8> = (0..1u32 << 20)
            .flat_map(|i| [i as u8, (i >> 8) as u8, 90, 255])
            .collect();
        let png = encode::rgba_png(1024, 1024, &texels);
        let (json, mut bin) = files::split(&files::textured("", true));
        let view = format!(
            r#""byteLength":24}},{{"buffer":0,"byteOffset":{},"byteLength":{}}}]"#,
            bin.len(),
            png.len()
        );
        bin.extend(png);
        let whole = format!(r#""byteLength":{}"#, bin.len());
        let json = json
            .replace(r#""byteLength":116"#, &whole)
            .replace(r#""byteLength":24}]"#, &view)
            .replace(r#""uri":"""#, r#""bufferView":5,"mimeType":"image/png""#);
        files::glb(&json, bin)
    }

    fn answered(canvas: &mut Canvas, now: &mut u64) -> (u64, Answer, String) {
        const PERIOD: u64 = 16_666_667;
        for _ in 0..50 {
            canvas.draw([96, 64], *now, PERIOD).unwrap();
            *now += PERIOD;
            let places = canvas.places.as_mut().unwrap();
            if let Some((id, answer)) = places.answer().unwrap() {
                return (id, answer, places.text.clone());
            }
        }
        panic!("no answer in 50 frames");
    }

    #[test]
    #[ignore = "requires the baked Vulkan bundle and a device"]
    fn a_model_fills_and_leaves_the_picture() {
        let bundle = std::fs::read(std::env::var("EXACT_LINUX_WORLD").unwrap()).unwrap();
        let digest = std::env::var("EXACT_LINUX_SHA").unwrap();
        let mut canvas = Canvas::preview(&bundle, &digest).unwrap();
        let mut now = 0;
        let mut send = |canvas: &mut Canvas, id, place: &str, bytes: Option<&[u8]>| {
            let places = canvas.places.as_mut().unwrap();
            places.send(id, place, bytes).unwrap();
            let answer = answered(canvas, &mut now);
            (answer, canvas.rgba.clone())
        };
        let (answer, empty) = send(&mut canvas, 1, "stage", None);
        assert_eq!(answer, (1, Answer::Cleared, String::new()));

        let moving = convert(&files::moving_triangle(files::THREE));
        let ((id, answer, text), shown) = send(&mut canvas, 2, "stage", Some(&moving));
        assert_eq!((id, answer), (2, Answer::Loaded));
        let clips: Vec<(String, f64)> = serde_json::from_str(&text).unwrap();
        let expected = files::THREE
            .iter()
            .map(|(name, seconds)| (name.to_string(), f64::from(*seconds)));
        assert_eq!(clips, expected.collect::<Vec<_>>());
        assert_ne!(shown, empty);

        // A refusal keeps the picture.
        let ((_, answer, why), kept) = send(&mut canvas, 3, "stage", Some(&moving[..40]));
        assert_eq!(answer, Answer::Refused);
        assert!(!why.is_empty());
        assert_eq!(kept, shown);
        let ((_, answer, why), _) = send(&mut canvas, 4, "attic", Some(&moving));
        assert_eq!(answer, Answer::Refused);
        assert!(why.contains("reserves no place"), "{why}");

        let still = convert(&files::triangle("", ""));
        let ((_, answer, text), _) = send(&mut canvas, 5, "stage", Some(&still));
        assert_eq!((answer, text.as_str()), (Answer::Loaded, "[]"));
        let (answer, cleared) = send(&mut canvas, 6, "stage", None);
        assert_eq!(answer, (6, Answer::Cleared, String::new()));
        assert_eq!(cleared, empty);
    }

    #[test]
    #[ignore = "requires the baked Vulkan bundle and a device"]
    fn each_frame_takes_a_request_while_an_earlier_model_loads() {
        const PERIOD: u64 = 16_666_667;
        let bundle = std::fs::read(std::env::var("EXACT_LINUX_WORLD").unwrap()).unwrap();
        let digest = std::env::var("EXACT_LINUX_SHA").unwrap();
        let mut canvas = Canvas::preview(&bundle, &digest).unwrap();
        let model = convert(&painted());
        let mut answers = [None; 12];
        let mut frames = 0;
        while answers.contains(&None) {
            assert!(frames < 120, "{answers:?}");
            let places = canvas.places.as_mut().unwrap();
            if frames < answers.len() {
                let bytes = (frames % 3 != 2 || frames == 11).then_some(model.as_slice());
                places.send(frames as u64, "stage", bytes).unwrap();
            }
            canvas
                .draw([96, 64], frames as u64 * PERIOD, PERIOD)
                .unwrap();
            let places = canvas.places.as_mut().unwrap();
            while let Some((id, answer)) = places.answer().unwrap() {
                assert_eq!(answers[id as usize].replace(answer), None);
            }
            frames += 1;
        }
        for (id, answer) in answers.into_iter().enumerate() {
            let expected = match id {
                11 => Answer::Loaded,
                2 | 5 | 8 => Answer::Cleared,
                _ => Answer::Refused,
            };
            assert_eq!(answer, Some(expected), "request {id}");
        }
    }
}
