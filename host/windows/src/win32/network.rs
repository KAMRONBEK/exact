//! Opening an address is interruptible at each WinRT operation: dropping the future cancels
//! the operation that it waits for.
use super::{opening::gather, *};
pub(in crate::win32) use exact_linux_api::videos::rendition::Rates;
use exact_linux_api::videos::rendition::{best, most, renditions, Rendition, Room, LIMIT};
use std::{future::IntoFuture, time::Instant};
use windows::{
    core::Interface,
    Foundation::{IReference, PropertyValue, TypedEventHandler, Uri},
    Media::Streaming::Adaptive::{
        AdaptiveMediaSource, AdaptiveMediaSourceDownloadCompletedEventArgs,
        AdaptiveMediaSourceResourceType,
    },
    Networking::Connectivity::{NetworkCostType, NetworkInformation},
    Storage::Streams::{Buffer, DataReader, InputStreamOptions},
    Web::Http::{HttpClient, HttpCompletionOption, HttpResponseMessageSource},
};

struct Cancel(Option<windows_future::IAsyncInfo>);

impl Drop for Cancel {
    fn drop(&mut self) {
        if let Some(op) = &self.0 {
            let _ = op.Cancel();
        }
    }
}

pub(super) async fn request<T>(
    operation: impl Interface + IntoFuture<Output = Result<T>>,
) -> Result<T> {
    let mut cancel = Cancel(Some(operation.cast()?));
    let result = operation.await;
    cancel.0 = None;
    result
}

fn unrestricted() -> Result<bool> {
    let cost = NetworkInformation::GetInternetConnectionProfile()?.GetConnectionCost()?;
    Ok(cost.NetworkCostType()? == NetworkCostType::Unrestricted
        && !cost.Roaming()?
        && !cost.OverDataLimit()?
        && !cost.ApproachingDataLimit()?)
}

/// How a stream starts.
pub(super) struct Start {
    pub room: Room,
    /// The app asks for the best start.
    pub best: bool,
    /// The speed of the clip, at least 1.
    pub speed: f64,
    pub rates: Rates,
}

pub(super) struct Opened {
    pub source: MediaSource,
    /// Absent for a file, and for a stream whose renditions the host does not know.
    pub stream: Option<Stream>,
}

/// Keeps the renditions of one stream to those that show more in its box.
pub(super) struct Stream {
    adaptive: AdaptiveMediaSource,
    renditions: Vec<Rendition>,
    limit: Option<u32>,
}

impl Stream {
    /// Follows the box. One without a size keeps the limit of the last.
    pub fn fit(&mut self, room: Room) {
        let limit = most(&self.renditions, room, |r| r.peak);
        if let Some(most) = limit.filter(|_| limit != self.limit) {
            self.limit = limit;
            let limit = PropertyValue::CreateUInt32(most).and_then(|n| n.cast::<IReference<u32>>());
            // If Windows refuses the limit, the stream plays without one.
            let _ = limit.and_then(|n| self.adaptive.SetDesiredMaxBitrate(&n));
        }
    }
}

pub(super) async fn open(url: String, start: Start) -> Result<Opened> {
    let uri = Uri::CreateUri(&HSTRING::from(&url))?;
    if !exact_linux_api::videos::stream(&url) {
        let source = MediaSource::CreateFromUri(&uri)?;
        return Ok(Opened {
            source,
            stream: None,
        });
    }
    let (adaptive, stream) = guided(&uri, &start).await?;
    // Without measurements the clip still plays, and the next one starts by its box alone.
    let _ = measure(&adaptive, start.rates);
    let source = MediaSource::CreateFromAdaptiveMediaSource(&adaptive)?;
    Ok(Opened { source, stream })
}

/// Records the rate of each segment that comes from the network.
fn measure(adaptive: &AdaptiveMediaSource, rates: Rates) -> Result<()> {
    type Done = AdaptiveMediaSourceDownloadCompletedEventArgs;
    let record = move |done: &Done| -> Result<()> {
        let cached = done.HttpResponseMessage().and_then(|r| r.Source());
        if done.ResourceType()? == AdaptiveMediaSourceResourceType::MediaSegment
            && cached != Ok(HttpResponseMessageSource::Cache)
        {
            let facts = done.Statistics()?;
            let took = facts.TimeToLastByteReceived()?.Value()?;
            let bytes = facts.ContentBytesReceivedCount()?;
            rates.transfer(Instant::now(), bytes, took.into());
        }
        Ok(())
    };
    adaptive.DownloadCompleted(&TypedEventHandler::new(
        move |_, done: windows::core::Ref<Done>| {
            // A download without its statistics leaves the earlier rates in place.
            let _ = done.ok().and_then(&record);
            Ok(())
        },
    ))?;
    Ok(())
}

/// Give Windows the original bytes and the final URL so relative entries,
/// encryption keys and later changes of quality keep their normal meaning.
async fn guided(uri: &Uri, start: &Start) -> Result<(AdaptiveMediaSource, Option<Stream>)> {
    let client = HttpClient::new()?;
    let response =
        request(client.GetWithOptionAsync(uri, HttpCompletionOption::ResponseHeadersRead)?).await?;
    response.EnsureSuccessStatusCode()?;
    let base = response.RequestMessage()?.RequestUri()?;
    let stream = request(response.Content()?.ReadAsInputStreamAsync()?).await?;
    let read = |most: usize| {
        let (stream, most) = (&stream, most as u32);
        async move {
            let buffer = Buffer::Create(most)?;
            let buffer =
                request(stream.ReadAsync(&buffer, most, InputStreamOptions::None)?).await?;
            let mut part = vec![0; buffer.Length()? as usize];
            DataReader::FromBuffer(&buffer)?.ReadBytes(&mut part)?;
            Ok::<_, Error>(part)
        }
    };
    let bytes = gather(LIMIT + 1, read).await?;
    let mut renditions = match bytes.len() > LIMIT {
        true => Vec::new(),
        false => renditions(&String::from_utf8_lossy(&bytes)),
    };
    // Windows reads a long master and a playlist of segments itself.
    if renditions.is_empty() {
        let created = request(AdaptiveMediaSource::CreateFromUriAsync(&base)?).await?;
        return Ok((created.MediaSource()?, None));
    }
    let memory = unsafe { SHCreateMemStream(Some(&bytes)) }.ok_or_else(Error::empty)?;
    let stream: IRandomAccessStream =
        unsafe { CreateRandomAccessStreamOverStream(&memory, BSOS_DEFAULT)? };
    let content = HSTRING::from("application/vnd.apple.mpegurl");
    let source = request(AdaptiveMediaSource::CreateFromStreamAsync(
        &stream.GetInputStreamAt(0)?,
        &base,
        &content,
    )?)
    .await?
    .MediaSource()?;
    // Windows knows a rendition by its `BANDWIDTH` and leaves out what it cannot decode.
    let playable: Vec<u32> = source.AvailableBitrates()?.into_iter().collect();
    renditions.retain(|r| playable.contains(&r.peak));
    if start.best && unrestricted().unwrap_or(false) {
        let budget = start.rates.budget(Instant::now());
        let budget = budget.map(|rate| rate / start.speed);
        if let Some(first) = best(&renditions, start.room, budget) {
            source.SetInitialBitrate(first.peak)?;
        }
    }
    let mut stream = Stream {
        adaptive: source.clone(),
        renditions,
        limit: None,
    };
    stream.fit(start.room);
    Ok((source, Some(stream)))
}

#[cfg(test)]
#[path = "../../tests/player/network.rs"]
mod tests;
