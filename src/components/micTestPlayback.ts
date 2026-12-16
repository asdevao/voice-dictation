/** Peak level the playback of a test recording is normalised to (about −3 dBFS). */
const PLAYBACK_TARGET_PEAK = 0.7;
/** Largest boost applied to a quiet recording (16 = +24 dB). */
const PLAYBACK_MAX_GAIN = 16;

/**
 * Gain for the playback of a test recording. A notebook microphone records
 * speech 20–40 dB below full scale, and a playback at that level is inaudible
 * on notebook speakers. The boost is limited so that a recording of noise
 * alone does not become loud noise.
 */
export function computePlaybackGain(
  buffer: Pick<AudioBuffer, 'numberOfChannels' | 'getChannelData'>,
): number {
  let peak = 0;
  for (let channel = 0; channel < buffer.numberOfChannels; channel += 1) {
    const data = buffer.getChannelData(channel);
    for (let index = 0; index < data.length; index += 1) {
      const value = Math.abs(data[index]);
      if (value > peak) {
        peak = value;
      }
    }
  }
  if (!(peak > 0)) {
    return 1;
  }
  return Math.min(PLAYBACK_TARGET_PEAK / peak, PLAYBACK_MAX_GAIN);
}
