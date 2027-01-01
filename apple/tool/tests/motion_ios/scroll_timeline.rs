use super::{anim_op, wire};
use exact_scene::motion::{encode_base64_motion, WireAnim, WireEasing, WireTimeline};

pub(super) fn checks() -> String {
    let encode =
        |tracks: &[WireAnim], timeline| encode_base64_motion(tracks, &[], Some(&timeline)).unwrap();
    let [vertical, horizontal] =
        [exact_scene::motion::VIEW_Y, exact_scene::motion::VIEW_X].map(|consumer| {
            encode(
                &[anim_op("fade", 1000., 0., 1., 0, 3, false, 0.6, 1.)],
                WireTimeline {
                    consumer,
                    range: [0., 100.],
                    percent_mask: 3,
                    ..Default::default()
                },
            )
        });
    let source = encode(
        &[],
        WireTimeline {
            source: 1,
            horizontal: true,
            ..Default::default()
        },
    );
    let scope = encode(
        &[],
        WireTimeline {
            scope: vec![1, 2, 12],
            ..Default::default()
        },
    );
    let mut fade = anim_op("fade", 1000., 0., 1., 0, 3, false, 0., 1.);
    fade.stops[1].translate = Some([32., 0., 0., 0.]);
    let range = WireTimeline {
        consumer: 1,
        range: [0., 16.],
        ..Default::default()
    };
    let card = |start: u8, end: u8, range, inset| {
        let timeline = WireTimeline {
            view: (start == 0).then_some(exact_scene::motion::WireViewSource {
                name: 12,
                horizontal: true,
                percent_mask: 1,
                inset,
            }),
            consumer: 12,
            range,
            percent_mask: 3 | start << 2 | end << 5,
            ..Default::default()
        };
        encode(&[fade.clone()], timeline)
    };
    let ranges = [0, 1, 2, 3].map(|code| card(code, code, [0., 100.], [0., 0.]));
    let inset = card(0, 0, [0., 100.], [10., 40.]);
    let crossing = [4, 5].map(|code| card(code, code, [0., 100.], [0., 0.]));
    let mixed = card(2, 3, [50., 50.], [0., 0.]);
    let food = encode(&[fade.clone()], range.clone());
    let mut responsive = fade.clone();
    responsive.stops[0].opacity = None;
    responsive.stops[1].opacity = Some(0.);
    responsive.stops[1].translate = Some([0., 0., 100., 0.]);
    for stop in &mut responsive.stops {
        stop.background = Some([0xff00_00ff, 0x00ff_00ff]);
    }
    let responsive = encode(&[responsive], range.clone());
    let descending = encode(
        &[fade.clone()],
        WireTimeline {
            range: [80., 20.],
            percent_mask: 3,
            ..range.clone()
        },
    );
    let step = encode(
        &[fade.clone()],
        WireTimeline {
            range: [8., 8.],
            ..range.clone()
        },
    );
    // A swipe left runs a range that descends.
    let [right, left, percent, knee] = [
        ([0., 64.], 0),
        ([0., -64.], 0),
        ([0., 100.], 3),
        ([0., 100.], exact_scene::motion::KNEE_MASK),
    ]
    .map(|(range, percent_mask)| {
        let range = WireTimeline {
            consumer: 2,
            range,
            percent_mask,
            ..Default::default()
        };
        encode(
            &[anim_op("fade", 1000., 0., 1., 0, 3, false, 0., 1.)],
            range,
        )
    });
    let [across, down] = [true, false].map(|horizontal| {
        let source = WireTimeline {
            source: 2,
            horizontal,
            drag: true,
            ..Default::default()
        };
        encode(&[], source)
    });
    fade.easing = WireEasing::PiecewiseLinear(vec![(0., 0.), (0.5, 0.8), (1., 1.)]);
    let timed = wire(&[fade.clone()], &[]);
    let indicator = encode(
        &[fade],
        WireTimeline {
            range: [4., 50.],
            percent_mask: 2,
            ..range
        },
    );
    format!(
        r#"
  do {{
    let tree = Snapshot()
    let root = SessionView(frame: window.bounds)
    window.addSubview(root)
    defer {{ root.removeFromSuperview() }}
    root.snapshot = tree
    func install(_ id: UInt32, _ view: UIView, _ parent: Int64, _ wire: String) {{
      view.tag = Int(id)
      root.views[id] = view
      root.addSubview(view)
      tree.parents[id] = parent
      tree.nodes[id] = ExactSceneNode(node: id, generation: 1, width: 100, height: 48)
      tree.keyframeAnims[id] = ExactSceneKeyframeAnim(node: id, flags: id > 2 ? 1 : 0)
      tree.keyframeWires[id] = Array(wire.utf8)
    }}
    let port = UIScrollView(frame: CGRect(x: 0, y: 0, width: 100, height: 48))
    port.contentInsetAdjustmentBehavior = .never
    port.contentSize = CGSize(width: 140, height: 48)
    port.contentInset.left = 4
    let food = UILabel(), bar = UIView()
    install(1, UIView(), -1, {scope:?})
    install(2, port, 1, {source:?})
    install(3, food, 2, {food:?})
    install(4, bar, 1, {indicator:?})
    root.syncMotionApply([1, 2, 3, 4])
    let clock = MotionHost.attached(to: root)!
    clock.reduceMotionOverride = false
    root.refreshMotionAppearance()
    func sample(_ x: CGFloat, _ value: CGFloat) {{
      port.contentOffset.x = x - 4
      check(abs(food.alpha - value) < 0.001, "Food opacity at \(x) was \(food.alpha)")
      check(abs(food.layer.transform.m41 - value * 32) < 0.01, "wrong scroll translation at \(x)")
      check(food.layer.animation(forKey: "exact.keyframe.0.opacity") == nil, "scroll started a clock")
    }}
    sample(-8, 0)
    sample(0, 0)
    sample(8, 0.5)
    sample(13, 0.8125)
    check(abs(bar.alpha - 0.8) < 0.001, "sibling missed the linear() midpoint")
    sample(16, 1)
    sample(64, 1)
    root.leftward = 2
    sample(36, 0.5)
    sample(44, 0)
    root.leftward = nil
    sample(4, 0.25)
    clock.reduceMotionOverride = true
    NotificationCenter.default.post(name: UIAccessibility.reduceMotionStatusDidChangeNotification, object: nil)
    sample(8, 1)
    clock.reduceMotionOverride = false
    root.refreshMotionAppearance()
    sample(8, 0.5)
    tree.keyframeWires[3] = Array({responsive:?}.utf8)
    root.overrideUserInterfaceStyle = .light
    root.syncMotionApply([3])
    check(food.layer.transform.m41 == 50 && food.layer.backgroundColor == clock.packedCGColor(0xff0000ff), "initial scroll pose")
    food.bounds.size = CGSize(width: 200, height: 48)
    root.syncMotionApply([3])
    check(food.layer.transform.m41 == 100, "resize lost percentage translation")
    root.overrideUserInterfaceStyle = .dark
    root.refreshMotionAppearance()
    check(food.layer.backgroundColor == clock.packedCGColor(0x00ff00ff), "stale timeline colour")
    tree.effects[3] = ExactSceneEffect(node: 3, opacity: 0.5)
    let transform = ExactSceneTransform(node: 3, tx: 10, ty: 0, tx_pct: 0, ty_pct: 0, tz: 0)
    tree.transforms[3] = transform
    root.syncMotionApply([3])
    root.reapplyMotionTransforms(MockRevision(transforms: [transform]))
    check(food.alpha == 0.25 && food.layer.transform.m41 == 105, "resting edit lost scroll pose")
    tree.effects[3] = nil
    tree.transforms[3] = nil
    tree.keyframeWires[3] = Array({descending:?}.utf8)
    root.syncMotionApply([3])
    sample(35, 0)
    sample(36, 1)
    port.contentSize.width = 80
    root.syncMotionApply([2])
    check(food.alpha == 1 && food.layer.transform.m41 == 0, "a negative extent started a timeline")
    port.contentSize.width = 140
    tree.keyframeWires[3] = Array({step:?}.utf8)
    root.syncMotionApply([3])
    sample(7, 0)
    sample(8, 1)
    sample(7, 0)
    tree.keyframeWires[3] = Array({food:?}.utf8)
    tree.keyframeAnims[2] = nil
    root.syncMotionApply([2, 3])
    check(food.alpha == 1 && bar.alpha == 1, "an absent source left a pose")
    check(port.delegate == nil, "unbound timeline kept its delegate")
    install(2, port, 1, {source:?})
    root.syncMotionApply([2])
    sample(6, 0.375)
    clock.resetRecycled(3, food, on: root)
    root.views[3] = nil
    install(5, food, 1, {timed:?})
    root.syncMotionApply([5])
    let timed = food.layer.animation(forKey: "exact.keyframe.0.opacity") as? CAKeyframeAnimation
    let values = timed?.values as? [NSNumber]
    check(values?.count == 3 && abs(values![1].doubleValue - 0.8) < 0.001, "timed linear() lost its knee")
    port.contentOffset.x = 0
    check(food.alpha == 1 && food.layer.transform.m41 == 0, "reused view followed its old source")
    MotionHost.detach(from: root)
    check(port.delegate == nil, "detached timeline kept its delegate")
    port.delegate = root
    root.syncMotionApply([1, 2, 4])
    MotionHost.detach(from: root)
    check(port.delegate === root, "timeline cleared a shared delegate")
    do {{
      let feed = UIScrollView(frame: CGRect(x: 0, y: 0, width: 120, height: 260))
      feed.contentInsetAdjustmentBehavior = .never
      feed.contentInset = UIEdgeInsets(top: 12, left: 0, bottom: 8, right: 0)
      feed.contentSize = CGSize(width: 360, height: 1200)
      feed.tag = 6
      root.views[6] = feed
      port.addSubview(feed)
      tree.parents[6] = 2
      tree.nodes[6] = ExactSceneNode(node: 6, generation: 1, width: 120, height: 260)
      tree.parents[7] = 6
      tree.nodes[7] = ExactSceneNode(node: 7, generation: 1, y: 240, width: 120, height: 600)
      let row = UILabel(), tall = UILabel(), side = UILabel()
      install(8, row, 7, {vertical:?})
      install(9, tall, 7, {vertical:?})
      install(10, side, 7, {horizontal:?})
      tree.nodes[8]?.y = 60
      tree.nodes[8]?.height = 60
      tree.nodes[9]?.y = 180
      tree.nodes[9]?.height = 300
      tree.nodes[10]?.x = 100
      tree.nodes[10]?.width = 80
      root.syncMotionApply([8, 9, 10])
      let host = MotionHost.attached(to: root)!
      host.reduceMotionOverride = false
      root.refreshMotionAppearance()
      func opacity(_ label: UILabel, _ expected: CGFloat) {{
        check(abs(label.alpha - expected) < 0.001, "view timeline \(label.tag) at \(feed.contentOffset) was \(label.alpha), expected \(expected)")
      }}
      opacity(row, 0.6)
      feed.contentOffset = CGPoint(x: 80, y: 198)
      opacity(row, 0.8)
      opacity(tall, 0.6 + 0.4 * 30 / 540)
      opacity(side, 0.8)
      tree.nodes[7]?.y = 330
      root.syncMotionApply([7])
      opacity(row, 0.68)
      tree.nodes[8]?.height = 120
      root.syncMotionApply([8])
      feed.contentOffset.y = 318
      opacity(row, 0.8)
      feed.bounds.size.height = 320
      feed.contentOffset.y = 288
      opacity(row, 0.8)
      feed.contentSize.height = 300
      root.syncMotionApply([6])
      opacity(row, 1)
      feed.bounds.size.height = 260
      feed.contentSize.height = 1200
      feed.contentOffset.y = 498
      opacity(row, 1)
      feed.contentOffset.y = 138
      opacity(row, 0.6)
      feed.contentOffset.x = 30
      opacity(side, 0.7)
      root.leftward = 6
      root.syncMotionApply([6])
      opacity(side, 0.9)
      root.leftward = nil
      root.credit.top = 40
      tree.nodes[7]?.y = 0
      tree.nodes[8]?.y = 120
      root.syncMotionApply([7, 8])
      feed.contentOffset.y = -12
      opacity(row, 0.75)
      feed.contentOffset.y = -42
      opacity(row, 0.75)
      tree.nodes[8]?.y = 1080
      root.syncMotionApply([8])
      feed.contentOffset.y = 948
      opacity(row, 0.75)
      feed.contentOffset.y = 978
      opacity(row, 0.75)
      root.credit = .zero
      tree.parents[7] = 1
      root.syncMotionApply([7])
      opacity(row, 1)
      check(feed.delegate == nil, "a moved group kept its old scroller")
      MotionHost.detach(from: root)
    }}
    do {{
      let strip = UIScrollView(frame: CGRect(x: 0, y: 0, width: 200, height: 100))
      strip.contentInsetAdjustmentBehavior = .never
      strip.contentSize = CGSize(width: 600, height: 100)
      install(11, strip, -1, {scope:?})
      tree.nodes[11] = ExactSceneNode(node: 11, generation: 1, width: 200, height: 100)
      for (i, wire) in {ranges:?}.enumerated() {{
        install(UInt32(i + 12), UILabel(), i == 0 ? 11 : 12, wire)
      }}
      tree.nodes[12]?.x = 300
      root.syncMotionApply([11, 12, 13, 14, 15])
      MotionHost.attached(to: root)!.reduceMotionOverride = false
      root.refreshMotionAppearance()
      // Chromium, in cover, contain, entry and exit order. The subject also translates.
      func sampleRanges(_ offset: CGFloat, _ expected: [CGFloat]) {{
        strip.contentOffset.x = offset
        for (i, value) in expected.enumerated() {{
          let actual = root.views[UInt32(12 + i)]!.alpha
          check(abs(actual - value) < 0.02, "range \(i) at \(offset) was \(actual), expected \(value)")
        }}
      }}
      sampleRanges(100, [0, 0, 0, 0])
      sampleRanges(150, [1/6, 0, 0.5, 0])
      sampleRanges(250, [0.5, 0.5, 1, 0])
      root.syncMotionApply([12])
      sampleRanges(350, [5/6, 1, 1, 0.5])
      sampleRanges(400, [1, 1, 1, 1])
      tree.keyframeWires[12] = Array({inset:?}.utf8)
      root.syncMotionApply([12])
      sampleRanges(190, [50/240, 0, 0.5, 0])
      sampleRanges(260, [0.5, 0.5, 1, 0])
      tree.keyframeWires[12] = Array({ranges:?}[0].utf8)
      tree.nodes[12]?.x = 350
      root.syncMotionApply([12])
      sampleRanges(450, [5/6, 1, 1, 0.5])
      tree.nodes[12]?.x = 50
      root.syncMotionApply([12])
      sampleRanges(-50, [0.5, 0.5, 1, 0])
      // A wider card crosses each edge over its full width. Its sibling
      // follows the interval from entry 50% to exit 50% through the scope.
      tree.keyframeWires[13] = Array({crossing:?}[0].utf8)
      tree.keyframeWires[14] = Array({crossing:?}[1].utf8)
      tree.keyframeWires[15] = Array({mixed:?}.utf8)
      tree.parents[15] = 11
      tree.nodes[12]?.x = 100
      tree.nodes[12]?.width = 300
      root.syncMotionApply([12, 13, 14, 15])
      sampleRanges(100, [0.4, 2/3, 0, 1/3])
      sampleRanges(200, [0.6, 1, 1/3, 2/3])
      MotionHost.detach(from: root)
    }}
    do {{
      let card = UIView(), good = UILabel(), again = UILabel(), endless = UILabel()
      install(1, UIView(), -1, {scope:?})
      install(2, card, 1, {across:?})
      install(3, good, 2, {right:?})
      install(4, again, 1, {left:?})
      install(5, endless, 1, {percent:?})
      for id in 3...5 as ClosedRange<UInt32> {{ tree.keyframeAnims[id]?.flags = 1 }}
      let swipe = GestureProbe(root, 2)
      root.gesture = swipe
      tree.gestures[2] = ExactSceneGesture()
      func drag(_ x: Double, _ y: Double = 0) {{
        swipe.values = [x, y, 1, 0, 1, -1]
        swipe.sampleAndApply(now: CACurrentMediaTime())
      }}
      func shows(_ goodAlpha: CGFloat, _ againAlpha: CGFloat, _ step: String) {{
        check(abs(good.alpha - goodAlpha) < 0.001 && abs(again.alpha - againAlpha) < 0.001,
          "\(step): \(good.alpha) and \(again.alpha)")
      }}
      swipe.values = [16, 0, 1, 0, 1, -1]
      root.syncMotionApply([1, 2, 3, 4, 5])
      let host = MotionHost.attached(to: root)!
      host.reduceMotionOverride = false
      root.refreshMotionAppearance()
      shows(0.25, 0, "a timeline that mounts during a drag")
      check(endless.alpha == 1, "a percentage of a drag had an effect")
      tree.keyframeWires[5] = Array({knee:?}.utf8)
      root.syncMotionApply([5])
      check(abs(endless.alpha - 0.25) < 0.001, "the knee range did not bind")
      for (x, right, left) in [(32.0, 0.5, 0.0), (64, 1, 0), (90, 1, 0), (8, 0.125, 0), (0, 0, 0),
        (-32, 0, 0.5), (-80, 0, 1)] as [(Double, CGFloat, CGFloat)]
      {{
        drag(x, 500)
        check(card.layer.transform.m41 == x, "the card left the finger")
        shows(right, left, "drag at \(x)")
        check(abs(endless.alpha - right) < 0.001, "the knee did not follow the card")
      }}
      host.reduceMotionOverride = true
      root.refreshMotionAppearance()
      drag(32)
      shows(0.5, 0, "Reduce Motion took the indicator from the finger")
      tree.keyframeWires[2] = Array({down:?}.utf8)
      root.syncMotionApply([2])
      drag(64, 16)
      shows(0.25, 0, "vertical axis")
      tree.keyframeWires[2] = Array({across:?}.utf8)
      tree.gestures[2] = nil
      root.gesture = nil
      root.syncMotionApply([2])
      shows(0, 0, "a removed gesture")
      MotionHost.detach(from: root)
    }}
  }}
"#
    )
}
