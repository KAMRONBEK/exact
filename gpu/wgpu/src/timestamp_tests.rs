use super::*;

#[test]
fn timestamp_conversion_handles_period_order_and_invalid_inputs() {
    type Convert = fn(u64, u64, f32) -> Option<u64>;
    let check = |f: Convert| -> Result<(), String> {
        if f(100, 100, 1.0) != Some(0) {
            return Err("equal ticks must yield 0 ns".into());
        }
        if f(0, u64::MAX, 1.0) != Some(u64::MAX) {
            return Err(format!(
                "unit period u64::MAX gave {:?}",
                f(0, u64::MAX, 1.0)
            ));
        }
        if f(100, 200, 41.666_668) != Some(4_167) {
            return Err(format!("scaled ticks gave {:?}", f(100, 200, 41.666_668)));
        }
        if f(200, 100, 1.0).is_some() {
            return Err("inverted ticks must yield None".into());
        }
        if f(0, 1 << 63, 2.0).is_some() || f(0, u64::MAX, 2.0).is_some() {
            return Err("overflowing ticks must yield None".into());
        }
        for bad in [0.0, -1.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            if f(10, 20, bad).is_some() {
                return Err(format!("invalid period {bad} must yield None"));
            }
        }
        Ok(())
    };
    check(|start, end, period| ticks_to_nanos(wgpu::Backend::Vulkan, start, end, period)).unwrap();
    let seeded_saturating: Convert = |start, end, period| {
        if !period.is_finite() || period <= 0.0 {
            return None;
        }
        if period == 1.0 {
            return Some(end.saturating_sub(start));
        }
        let rounded = ((end.saturating_sub(start) as f64) * f64::from(period)).round();
        (rounded.is_finite() && rounded < 18_446_744_073_709_551_616.0).then_some(rounded as u64)
    };
    assert!(
        check(seeded_saturating)
            .expect_err("inverted tick seed not refused")
            .contains("inverted ticks")
    );
    let seeded_overflow_le: Convert = |start, end, period| {
        if !period.is_finite() || period <= 0.0 {
            return None;
        }
        let delta = end.checked_sub(start)?;
        if period == 1.0 {
            return Some(delta);
        }
        let nanos = (delta as f64) * f64::from(period);
        (nanos.is_finite() && nanos <= u64::MAX as f64).then_some(nanos.round() as u64)
    };
    assert!(
        check(seeded_overflow_le)
            .expect_err("2^64 overflow seed not refused")
            .contains("overflowing ticks")
    );
    let seeded_unscaled: Convert = |start, end, _| end.checked_sub(start);
    assert!(
        check(seeded_unscaled)
            .expect_err("unscaled tick seed not refused")
            .contains("scaled ticks")
    );
}

#[test]
fn metal_counter_errors_are_unavailable() {
    let nanos = |start, end| ticks_to_nanos(wgpu::Backend::Metal, start, end, 1.0);
    assert_eq!(nanos(7, 11), Some(4));
    assert_eq!(nanos(7, u64::MAX), None);
    assert_eq!(nanos(u64::MAX, 11), None);
    assert_eq!(nanos(u64::MAX, u64::MAX), None);
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use super::*;

    fn timed() -> Option<WgpuDevice> {
        match pollster::block_on(WgpuDevice::new(Capabilities::TIMESTAMP_QUERIES)) {
            Err(e) if e.starts_with("unavailable capability TimestampQueries") => None,
            result => Some(result.unwrap()),
        }
    }

    fn wait(device: &WgpuDevice) {
        device
            .raw
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(std::time::Duration::from_secs(10)),
            })
            .unwrap();
    }

    // Exercise Metal's submission order on any timestamp-capable adapter.
    fn capture(device: &mut WgpuDevice, id: u64) {
        device.adapter.backend = wgpu::Backend::Metal;
        let mut frame = exact_gpu_web_fixture::scene(1);
        frame
            .commands
            .retain(|c| !matches!(c, Command::Present { .. }));
        if id > 1 {
            let start = frame
                .commands
                .iter()
                .position(|c| matches!(c, Command::BeginRenderPass(_)))
                .unwrap();
            frame.commands.drain(..start);
        }
        device.submit(SubmissionId(id), &frame);
        wait(device);
    }

    fn capture_replies(device: &mut WgpuDevice) -> Vec<Reply> {
        let mut replies = device.poll();
        assert!(
            replies
                .iter()
                .any(|r| matches!(r.body, ReplyBody::Committed))
        );
        assert!(
            replies
                .iter()
                .any(|r| matches!(r.body, ReplyBody::Readback { .. }))
        );
        replies.retain(|r| {
            !matches!(
                r.body,
                ReplyBody::Committed | ReplyBody::PipelineReady(_) | ReplyBody::Readback { .. }
            )
        });
        replies
    }

    fn pending_slot(device: &mut WgpuDevice) -> &mut FrameTimestamps {
        device.timestamps.iter_mut().find(|t| t.pending()).unwrap()
    }

    fn timing(id: u64, pass: u32, nanos: Option<u64>) -> Reply {
        Reply {
            submission: SubmissionId(id),
            generation: 1,
            body: ReplyBody::PassTime { pass, nanos },
        }
    }

    fn check_deferred_capture(device: &mut WgpuDevice, id: u64) {
        capture(device, id);
        assert_eq!(capture_replies(device), []);
        assert!(device.pending());
        wait(device);
        let replies = device.poll();
        assert!(
            matches!(replies.as_slice(), [Reply {
            submission, generation: 1, body: ReplyBody::PassTime { pass: 0, nanos: Some(_) }
        }] if *submission == SubmissionId(id)),
            "{replies:?}"
        );
        assert!(!device.pending());
    }

    #[test]
    fn deferred_resolve_and_map_failures_retire_only_their_own_slots() {
        let Some(mut device) = timed() else { return };
        capture(&mut device, 1);
        pending_slot(&mut device).resolve_buf.destroy();
        assert_eq!(capture_replies(&mut device), [timing(1, 0, None)]);
        let pool = device.timestamp_pool().unwrap();
        assert_eq!(pool.slot_capacity, 7);
        assert_eq!(pool.busy_slots, 0);
        assert_eq!(pool.completed_submission, Some(1));

        capture(&mut device, 2);
        assert_eq!(capture_replies(&mut device), []);
        let pool = device.timestamp_pool().unwrap();
        assert_eq!(pool.busy_slots, 1);
        assert_eq!(pool.completed_submission, Some(2));
        // Cancel the real map before the next device poll runs its callback.
        pending_slot(&mut device).read_buf.unmap();
        assert_eq!(device.poll(), [timing(2, 0, None)]);
        assert_eq!(device.timestamps.len(), 6);

        capture(&mut device, 3);
        // The copy can succeed even when the map request fails validation.
        pending_slot(&mut device).read_buf = device.raw.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 16,
            usage: wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        assert_eq!(capture_replies(&mut device), [timing(3, 0, None)]);
        assert_eq!(device.timestamps.len(), 5);
        check_deferred_capture(&mut device, 4);
        device.simulate_loss();
        device.recover().unwrap();
        assert_eq!(device.timestamp_pool().unwrap().completed_submission, None);
    }

    #[test]
    fn loss_before_deferred_resolve_skips_the_map() {
        let Some(mut device) = timed() else { return };
        capture(&mut device, 1);
        device.raw.destroy();
        device.raw.poll(wgpu::PollType::Poll).unwrap();
        // The loss callback fired after the host last drained device events.
        device.poll_timestamps();
        assert!(!device.timestamps.iter().any(FrameTimestamps::pending));
        let replies = capture_replies(&mut device);
        assert_eq!(replies.len(), 1);
        assert_eq!(replies[0].body, ReplyBody::DeviceLost { generation: 1 });
    }

    #[test]
    fn reservation_refuses_loss_delivered_on_the_next_poll() {
        let Some(mut device) = timed() else { return };
        device.timestamps.clear();
        device.raw.destroy();
        let error = pollster::block_on(device.reserve_timestamps()).unwrap_err();
        assert!(error.contains("retry without timestamps"));
        assert!(device.timestamps.is_empty());
    }

    #[cfg(debug_assertions)]
    #[test]
    fn disabling_the_seed_restores_timing() {
        let Some(mut device) = timed() else { return };
        device.seed_drop_timestamps(true);
        for id in 1..=8 {
            capture(&mut device, id);
            assert_eq!(capture_replies(&mut device), [timing(id, 0, None)]);
        }
        device.seed_drop_timestamps(false);
        check_deferred_capture(&mut device, 9);
        assert_eq!(device.timestamps.len(), 8);
    }

    #[test]
    fn passes_beyond_the_query_limit_are_unavailable() {
        let Some(mut device) = timed() else { return };
        let mut ts = device.timestamps.pop().unwrap();
        for pass in 0..2048 {
            assert_eq!(ts.alloc(pass).unwrap().1, pass);
        }
        assert!(ts.alloc(2048).is_none());
        assert_eq!(ts.query_count(), 4096);
        // Map the zeroed buffer directly to check the boundary without 2,048 draws.
        device.adapter.backend = wgpu::Backend::Vulkan;
        device.current = SubmissionId(1);
        device.map_timestamps(ts);
        wait(&device);
        let replies = device.poll();
        assert_eq!(replies.len(), 2049);
        assert_eq!(replies[2047], timing(1, 2047, Some(0)));
        assert_eq!(replies[2048], timing(1, 2048, None));
    }
}
