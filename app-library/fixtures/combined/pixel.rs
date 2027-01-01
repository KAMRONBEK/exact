// Check a patch at the horizontal center, clear of the button and screen edges.
// The same shader is displayed in sRGB or Display P3.
pub fn blue_surface(bytes: &[u8]) -> bool {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let frame = reader.next_frame(&mut pixels).unwrap();
    let stride = frame.color_type.samples();
    assert!(stride >= 3);
    let middle = frame.width as usize / 2;
    let mut height = 0;
    for row in pixels[..frame.buffer_size()].chunks_exact(frame.line_size) {
        if row[(middle - 24) * stride..(middle + 24) * stride]
            .chunks_exact(stride)
            .all(|p| p[0] < 40 && (110..210).contains(&p[1]) && p[2] > 230)
        {
            height += 1;
            if height == 32 {
                return true;
            }
        } else {
            height = 0;
        }
    }
    false
}
