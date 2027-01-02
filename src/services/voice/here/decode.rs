//! Recordings as the plain sound that TinyASR listens to. They're files from outside, so this only runs in the
//! process of its own that `here` starts.

use std::io::Cursor;

use opus_pure::{OpusDecoder, packet};
use symphonia::core::codecs::audio::well_known::CODEC_ID_OPUS;
use symphonia::core::codecs::audio::{AudioCodecParameters, AudioDecoder, AudioDecoderOptions};
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;
use tinyasr::{SAMPLE_RATE, lid};

/// What microphones record in. Anything else is made up.
const RATES: std::ops::RangeInclusive<u32> = 8_000..=96_000;
const MAX_CHANNELS: usize = 8;

/// How long a packet of Opus can be at most, in samples: 120 ms.
const MAX_OPUS: usize = SAMPLE_RATE as usize * 120 / 1000;

/// Recordings are often a little longer than what the browser counted.
const SPARE_SECONDS: usize = 5;

#[derive(Debug, PartialEq, Eq)]
pub enum Unusable {
    Unreadable,
    TooLong,
}

/// The sound of a recording in one channel, 16,000 times a second. What's readable before it breaks off counts,
/// because a browser that's closed while recording leaves it like that.
pub fn decode(recording: Vec<u8>, max_seconds: u32) -> Result<Vec<f32>, Unusable> {
    let stream = MediaSourceStream::new(Box::new(Cursor::new(recording)), MediaSourceStreamOptions::default());
    let mut reader = symphonia::default::get_probe()
        .probe(
            &Hint::new(),
            stream,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|_| Unusable::Unreadable)?;
    let track = reader.default_track(TrackType::Audio).ok_or(Unusable::Unreadable)?;
    let track_id = track.id;
    let sound = track
        .codec_params
        .as_ref()
        .and_then(|params| params.audio())
        .ok_or(Unusable::Unreadable)?;
    let mut unpacker = Unpacker::of(sound).ok_or(Unusable::Unreadable)?;
    let mut samples = Vec::new();

    while let Ok(Some(packet)) = reader.next_packet() {
        if packet.track_id != track_id {
            continue;
        }

        // One bad packet is a click, and the next ones are still fine...
        let _ = unpacker.add(&packet, &mut samples);

        if samples.len() > (max_seconds as usize + SPARE_SECONDS) * unpacker.rate() as usize {
            return Err(Unusable::TooLong);
        }
    }

    if samples.is_empty() {
        return Err(Unusable::Unreadable);
    }

    // A number that isn't one would spread to everything after it...
    for sample in &mut samples {
        *sample = if sample.is_finite() {
            sample.clamp(-1.0, 1.0)
        } else {
            0.0
        };
    }

    Ok(match unpacker.rate() {
        SAMPLE_RATE => samples,
        rate => lid::resample(&samples, rate, SAMPLE_RATE),
    })
}

enum Unpacker {
    /// It makes one channel of any Opus by itself, at the rate that's wanted.
    Opus(Box<OpusDecoder>),
    Other {
        decoder: Box<dyn AudioDecoder>,
        /// Empty until the first packet says so. Files can claim another one.
        rate: Option<u32>,
        /// Kept, so not every packet needs a new one.
        channels: Vec<f32>,
    },
}

impl Unpacker {
    fn of(sound: &AudioCodecParameters) -> Option<Self> {
        if sound.codec == CODEC_ID_OPUS {
            let decoder = OpusDecoder::new(i32::try_from(SAMPLE_RATE).ok()?, 1).ok()?;

            return Some(Self::Opus(Box::new(decoder)));
        }

        let decoder = symphonia::default::get_codecs()
            .make_audio_decoder(sound, &AudioDecoderOptions::default())
            .ok()?;

        Some(Self::Other {
            decoder,
            rate: None,
            channels: Vec::new(),
        })
    }

    fn rate(&self) -> u32 {
        match self {
            Self::Opus(_) => SAMPLE_RATE,
            Self::Other { rate, .. } => rate.unwrap_or(SAMPLE_RATE),
        }
    }

    fn add(&mut self, packet: &symphonia::core::packet::Packet, samples: &mut Vec<f32>) -> Option<()> {
        match self {
            Self::Opus(decoder) => {
                let length = packet::samples(&packet.data, i32::try_from(SAMPLE_RATE).ok()?).ok()?;
                let mut sound = [0.0; MAX_OPUS];
                let made = decoder.decode(&packet.data, length, sound.get_mut(..length)?).ok()?;

                samples.extend_from_slice(sound.get(..made)?);
            }
            Self::Other {
                decoder,
                rate,
                channels,
            } => {
                let sound = decoder.decode(packet).ok()?;
                let (found, count) = (sound.spec().rate(), sound.spec().channels().count());

                // Another rate halfway would only sound like noise...
                if !RATES.contains(&found)
                    || !(1..=MAX_CHANNELS).contains(&count)
                    || rate.is_some_and(|rate| rate != found)
                {
                    return None;
                }

                *rate = Some(found);
                sound.copy_to_vec_interleaved(channels);
                samples.extend(
                    channels
                        .chunks_exact(count)
                        .map(|moment| moment.iter().sum::<f32>() / count as f32),
                );
            }
        }

        Some(())
    }
}
