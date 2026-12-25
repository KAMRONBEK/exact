use super::*;
use crate::WgpuDevice;
use exact_gpu_device::*;

fn steady_uploads(replace_belt: bool) -> u64 {
    let mut device = pollster::block_on(WgpuDevice::new(Capabilities::default())).unwrap();
    device.submit(
        SubmissionId(1),
        &Frame {
            commands: vec![Command::CreateBuffer(
                Handle::new(0, 1),
                BufferDesc {
                    size: 65536,
                    usage: BufferUsage::COPY_DST,
                },
            )],
            bytes: vec![],
        },
    );
    let frame = Frame {
        commands: vec![Command::WriteBuffer {
            buffer: Handle::new(0, 1),
            offset: 0,
            bytes: ByteRange {
                offset: 0,
                length: 65536,
            },
        }],
        bytes: vec![0; 65536],
    };
    let mut allocations = 0;
    for i in 0..101 {
        if replace_belt {
            device.uploads = UploadBelt::new();
        }
        let before = device.staging_allocations();
        device.submit(SubmissionId(i + 2), &frame);
        if i > 0 {
            allocations += device.staging_allocations() - before;
        }
        device
            .raw
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
        assert!(
            device
                .poll()
                .iter()
                .all(|r| !matches!(r.body, ReplyBody::Fault { .. } | ReplyBody::Refused(_)))
        );
    }
    eprintln!(
        "STAGING steady_frames=100 bytes_per_frame=65536 replace_belt={replace_belt} allocations={allocations}"
    );
    allocations
}
#[test]
fn steady_uploads_allocate_zero_after_first_frame() {
    assert_eq!(steady_uploads(false), 0);
}
#[test]
fn seeded_upload_replaces_belt_each_frame() {
    assert_ne!(steady_uploads(true), 0);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn small_uploads_recycle_after_the_map_budget_fills() {
    let device = pollster::block_on(WgpuDevice::new(Capabilities::default())).unwrap();
    let target = device.raw.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: 480 * 4,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let buffers = BTreeMap::from([(0, target)]);
    let mut belt = UploadBelt::new();
    // Hold real map replies so fast devices see the same queue depth.
    let (hold, replies) = mpsc::channel();
    let deliver = std::mem::replace(&mut belt.tx, hold);
    let drain = || {
        device
            .raw
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap()
    };
    // At 128 pending 64 KiB maps, the next 16 uploads need only their eight bytes.
    // Then release one map per submission and expect no more allocations.
    for i in 0..480u32 {
        if i >= 144 {
            if (i - 144).is_multiple_of(128) {
                drain();
            }
            assert_eq!(belt.in_flight, 128);
            deliver.send(replies.try_recv().unwrap()).unwrap();
        }
        let offset = u64::from(i) * 4;
        for word in [!i, i] {
            belt.write(&device.queue, 0, &buffers[&0], offset, &word.to_le_bytes());
        }
        belt.flush(&device.raw, &device.queue, &buffers);
    }
    assert_eq!(belt.stats.allocations, 144);
    assert_eq!(belt.stats.allocated_bytes, 8 * 1024 * 1024 + 16 * 8);
    let target = &buffers[&0];
    target.map_async(wgpu::MapMode::Read, .., |result| result.unwrap());
    drain();
    let (failed, _) = replies.try_recv().unwrap();
    deliver.send((failed, false)).unwrap();
    belt.reclaim();
    assert!(belt.free.is_empty());
    for reply in replies.try_iter() {
        deliver.send(reply).unwrap();
    }
    belt.reclaim();
    assert!(!belt.pending());
    assert_eq!(belt.in_flight_bytes, 0);
    assert_eq!(belt.free.len(), MAX_FREE_CHUNKS);
    let expected: Vec<_> = (0..480u32).flat_map(u32::to_le_bytes).collect();
    assert_eq!(&*target.get_mapped_range(..).unwrap(), expected);
}
