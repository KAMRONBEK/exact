function fail(code, message) {
  throw Object.assign(new Error(message), {code});
}

// A crop is measured on the upright picture, reduced to 4096 pixels like the detectors' boxes.
function place(bitmap, {x, y, width, height}) {
  const scale = Math.min(1, 4096 / Math.max(bitmap.width, bitmap.height));
  const w = Math.max(1, Math.round(bitmap.width * scale));
  const h = Math.max(1, Math.round(bitmap.height * scale));
  const right = x + width, bottom = y + height;
  if (!(x >= 0 && y >= 0 && right > x && bottom > y && right <= w && bottom <= h)) {
    fail("invalidArgument", "Choose a nonempty rectangle inside the upright picture.");
  }
  const left = Math.floor(x), top = Math.floor(y);
  return [left, top, Math.ceil(right) - left, Math.ceil(bottom) - top, w, h];
}

/*cut{*/async function cropPNG(file, crop) {
  if (!file.size || file.size > 50 * 1024 * 1024) {
    fail("InvalidStateError", "Choose a decodable picture up to 50 MiB.");
  }
  const bitmap = await createImageBitmap(file, {imageOrientation: "from-image"}).catch(() =>
    fail("InvalidStateError", "Choose a decodable picture up to 50 MiB."));
  try {
    const [left, top, width, height, w, h] = place(bitmap, crop);
    const canvas = new OffscreenCanvas(width, height);
    canvas.getContext("2d").drawImage(bitmap, -left, -top, w, h);
    return await canvas.convertToBlob({type: "image/png"});
  } finally {
    bitmap.close();
  }
}

/*}else{*//*}cut*//*resize{*/
// The page can end while it decodes a very large picture, so read the size first.
async function measure(file) {
  const picture = new Image();
  const url = URL.createObjectURL(file);
  try {
    await new Promise((resolve, reject) => {
      picture.onload = resolve;
      picture.onerror = reject;
      picture.src = url;
    });
    return picture.naturalWidth * picture.naturalHeight;
  } finally {
    URL.revokeObjectURL(url);
  }
}

async function resizeJPEG(file, {crop, maxSide, maxBytes, quality}, signal) {
  maxSide ??= 2048;
  quality ??= 0.9;
  if (!(maxSide >= 1 && maxSide <= 4096)) fail("invalidArgument", "Choose a maxSide from 1 to 4096 pixels.");
  if (!(quality >= 0 && quality <= 1)) fail("invalidArgument", "Choose a quality from 0 to 1.");
  if (maxBytes != null && !(maxBytes > 0)) fail("invalidArgument", "Choose a maxBytes of at least 1.");
  const refuse = () => fail("InvalidStateError", "Choose a decodable picture up to 50 MiB and 64 megapixels.");
  if (!file.size || file.size > 50 * 1024 * 1024) refuse();
  const pixels = await measure(file).catch(refuse);
  if (!(pixels > 0 && pixels <= 64e6)) refuse();
  signal?.throwIfAborted();
  const bitmap = await createImageBitmap(file, {imageOrientation: "from-image"}).catch(refuse);
  try {
    const [left, top, width, height, w, h] = crop
      ? place(bitmap, crop) : [0, 0, bitmap.width, bitmap.height, bitmap.width, bitmap.height];
    const most = Math.max(width, height);
    let side = Math.min(maxSide, most);
    for (let i = 0; i < 6; i++) {
      signal?.throwIfAborted();
      const scale = side / most;
      const canvas = new OffscreenCanvas(
        Math.max(1, Math.round(width * scale)), Math.max(1, Math.round(height * scale)));
      const page = canvas.getContext("2d", {alpha: false});
      page.fillStyle = "#fff";
      page.fillRect(0, 0, canvas.width, canvas.height);
      page.imageSmoothingQuality = "high";
      page.drawImage(bitmap, -left * scale, -top * scale, w * scale, h * scale);
      const jpeg = await canvas.convertToBlob({type: "image/jpeg", quality});
      if (maxBytes == null || jpeg.size <= maxBytes) return [jpeg, canvas.width, canvas.height];
      if (quality > 0.75) quality = 0.75;
      else side = Math.max(1, side * 0.95 * Math.sqrt(maxBytes / jpeg.size));
    }
  } finally {
    bitmap.close();
  }
  fail("OperationError", "No copy of this picture fits in maxBytes.");
}
/*}else{*//*}resize*/
export function implementation(context) {
  const {crops} = context;
  let closed = false;
  async function read(image) {
    let file = context.photo(image) ?? crops.get(image);
    if (!file && /^app:\/(data|cache)\//.test(image)) {
      const allowed = context.config.folders.some(path => image === path || image.startsWith(path + "/"));
      if (!allowed) fail("NotAllowedError", "Grant fs.read for this picture.");
      const app = await context.sources();
      file = await app?.__exactStoredFile?.(image);
    }
    // `pickFiles`, `takePhoto` and `readImage` return such addresses. A revoked one cannot be read.
    if (!file && image.startsWith("blob:")) {
      file = await fetch(image).then(r => r.blob()).catch(() => undefined);
    }
    return file ?? fail("NotFoundError", "Choose a picture that still exists.");
  }
  function keep(blob, name, signal) {
    signal?.throwIfAborted();
    if (closed) fail("Cancelled", "The page has closed.");
    const path = `app:/tmp/picked/${crypto.randomUUID()}/${name}`;
    crops.set(path, blob);
    return path;
  }
  return {
    /*cut{*/async cropImage({image, crop}, signal) {
      return keep(await cropPNG(await read(image), crop), "crop.png", signal);
    },
    /*}else{*//*}cut*//*resize{*/async resizeImage({image, ...options}, signal) {
      const [jpeg, width, height] = await resizeJPEG(await read(image), options, signal);
      return {path: keep(jpeg, "resized.jpg", signal), size: jpeg.size, width, height};
    },
    /*}else{*//*}resize*/destroy() {
      closed = true;
      crops.clear();
    },
  };
}
