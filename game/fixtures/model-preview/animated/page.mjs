/** A previewer of models that move: the app says which of a model's animations plays. */
export default {
  name: 'animated-preview',
  package: 'exact-game-animated-preview',
  title: 'Animated preview',
  tier: 'whole',
  seed: 1,
  shaders: 'lit 3D models, their joints and tone mapping in fixture.wasm',
  start: options => ({}),
  keys: {},
  glb: { large_pictures: 'shrink' },
  // The stable standard library is not built for size.
  allowances: { stable: { sort: 16_569 } },
  // Names a delivery still holds until the engine's owners of them change. Each list only falls.
  namesHeld: {
    nightly: ['Animate', 'Args', 'Entity', 'Environment', 'Fill', 'ModelLook', 'Pose', 'Quat', 'Solid', 'Vec3'],
    stable: ['Animate', 'Args', 'Entity', 'Environment', 'Fill', 'ModelLook', 'Pose', 'Quat', 'Solid', 'Vec3', 'WorldPose'],
  },
  embed: { html: 'web/embed.html', command: 'commands' },
};
