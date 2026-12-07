// Agent no-store readRange fixture with multi-slash app, bundle, and home grants and no doc:/ or native grants (#3640).
const appId = "dev.exact.read-range-agent";
const grants =
  "fs.read app:/data//games\nfs.read app:/cache//\nfs.read bundle:/Resources/shipped\nfs.read home:/allowed\n";
const boundary = 12_582_900;

async function classify(fn: () => Promise<unknown>): Promise<string> {
  try {
    await fn();
    return "ok";
  } catch (e: any) {
    const notSupported = e.name === "NotSupportedError" ? "NotSupported" : "";
    const limit = e.message.includes("storage result exceeds its byte limit") ? "LIMIT" : "";
    return `${e.kind}:${e.code}:${notSupported}:${limit}`;
  }
}

async function answer(_source: string, args: unknown[], _store: any, storage: any): Promise<{ text: string }> {
  if (args[0] === "desktop") {
    const parts = [
      `desktop=${await classify(() => storage.fs.readRange("desktop:/note.txt", 0, 4))}`,
      `desktopOver=${await classify(() => storage.fs.readRange("desktop:/note.txt", 0, boundary + 1))}`,
    ];
    return { text: parts.join(" ") };
  }
  const parts = [
    `multiOver=${await classify(() => storage.fs.readRange("app:/data/games/rom", 0, boundary + 1))}`,
    `multiMiss=${await classify(() => storage.fs.readRange("app:/data/games/rom", 0, 10))}`,
    `trailMiss=${await classify(() => storage.fs.readRange("app:/cache/x", 0, 10))}`,
    `rootZero=${await classify(() => storage.fs.readRange("app:/cache", 0, 0))}`,
    `rootSlash=${await classify(() => storage.fs.readRange("app:/cache/", 0, 0))}`,
    `rootOver=${await classify(() => storage.fs.readRange("app:/cache", 0, boundary + 1))}`,
    `outside=${await classify(() => storage.fs.readRange("app:/data/other", 0, 10))}`,
    `bundleOver=${await classify(() => storage.fs.readRange("bundle:/Resources/shipped/asset.bin", 0, boundary + 1))}`,
    `bundleMiss=${await classify(() => storage.fs.readRange("bundle:/Resources/shipped/asset.bin", 0, 10))}`,
    `bundleDeniedOver=${await classify(() => storage.fs.readRange("bundle:/other/asset.bin", 0, boundary + 1))}`,
    `bundleDenied=${await classify(() => storage.fs.readRange("bundle:/other/asset.bin", 0, 10))}`,
    `bundleRootDenied=${await classify(() => storage.fs.readRange("bundle:/", 0, 0))}`,
    `bundleTrav=${await classify(() => storage.fs.readRange("bundle:/Resources/shipped/../secret", 0, 4))}`,
    `bundleNul=${await classify(() => storage.fs.readRange("bundle:/Resources/shipped/a\0b", 0, 4))}`,
    `homeOver=${await classify(() => storage.fs.readRange("home:/allowed/file.bin", 0, boundary + 1))}`,
    `homeMiss=${await classify(() => storage.fs.readRange("home:/allowed/file.bin", 0, 10))}`,
    `homeDeniedOver=${await classify(() => storage.fs.readRange("home:/.ssh/key", 0, boundary + 1))}`,
    `homeDenied=${await classify(() => storage.fs.readRange("home:/.ssh/key", 0, 10))}`,
    `homeDot=${await classify(() => storage.fs.readRange("home:/allowed/./file.bin", 0, 4))}`,
    `homeTrav=${await classify(() => storage.fs.readRange("home:/allowed/../secret", 0, 4))}`,
    `docOver=${await classify(() => storage.fs.readRange("doc:/1/file", 0, boundary + 1))}`,
    `docMiss=${await classify(() => storage.fs.readRange("doc:/1/file", 0, 10))}`,
    `nativeOver=${await classify(() => storage.fs.readRange("/etc/passwd", 0, boundary + 1))}`,
    `nativeMiss=${await classify(() => storage.fs.readRange("/etc/passwd", 0, 10))}`,
    `relOver=${await classify(() => storage.fs.readRange("relative/path", 0, boundary + 1))}`,
    `relMiss=${await classify(() => storage.fs.readRange("relative/path", 0, 10))}`,
  ];
  return { text: parts.join(" ") };
}

(globalThis as any).exact = { abi: 1, appId, grants, answer };
