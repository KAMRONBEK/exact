//! A preview stream includes the embedded audio track of each trimmed clip.
use super::{audio::cuts::Timeline, network::request, *};
use std::io::Write;
use windows::{
    Media::Editing::{MediaClip, MediaComposition},
    Storage::StorageFile,
};

/// Release the stream and its clips before removing their backing file.
pub(super) struct Preview {
    _stream: windows::Media::Core::MediaStreamSource,
    _composition: MediaComposition,
    _file: tempfile::TempPath,
}

pub(super) struct Opened {
    pub source: MediaSource,
    pub clock: Timeline,
    pub preview: Box<Preview>,
}

pub(super) async fn open(files: MediaFiles, id: String, list: Arc<str>) -> Result<Opened> {
    let (MediaFiles::Online(files, _) | MediaFiles::Snapshots(files)) = files else {
        return Err(Error::empty());
    };
    let movie = files
        .get(&id)
        .filter(|f| f.mime == "video/mp4")
        .ok_or_else(Error::empty)?;
    // MediaClip takes a StorageFile. Write the snapshot once, whatever the number of cuts.
    let mut file = tempfile::Builder::new().suffix(".mp4").tempfile()?;
    file.write_all(&movie.bytes)?;
    let path = file.into_temp_path();
    let storage = request(StorageFile::GetFileFromPathAsync(&HSTRING::from(
        path.as_os_str(),
    ))?)
    .await?;
    let original = request(MediaClip::CreateFromFileAsync(&storage)?).await?;
    let size = original.GetVideoEncodingProperties()?;
    let (w, h) = video::checked_size(size.Width()?, size.Height()?)?;
    let duration = original.OriginalDuration()?.Duration;
    let clock = Timeline::new(&list, duration).ok_or_else(Error::empty)?;
    let composition = MediaComposition::new()?;
    let clips = composition.Clips()?;
    for (start, end) in clock.ranges() {
        let clip = original.Clone()?;
        clip.SetTrimTimeFromStart(TimeSpan { Duration: start })?;
        clip.SetTrimTimeFromEnd(TimeSpan {
            Duration: duration - end,
        })?;
        clips.Append(&clip)?;
    }
    let stream = composition.GeneratePreviewMediaStreamSource(w as i32, h as i32)?;
    let source = MediaSource::CreateFromMediaStreamSource(&stream)?;
    Ok(Opened {
        source,
        clock,
        preview: Box::new(Preview {
            _stream: stream,
            _composition: composition,
            _file: path,
        }),
    })
}
