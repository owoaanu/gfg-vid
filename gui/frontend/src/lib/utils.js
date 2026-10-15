/**
 * Formatting and mathematical utilities for timecodes and durations.
 */

export function formatDuration(totalSeconds) {
  if (totalSeconds === undefined || totalSeconds === null || isNaN(totalSeconds)) return '00:00';
  const sec = Math.max(0, Math.round(totalSeconds));
  const h = Math.floor(sec / 3600);
  const m = Math.floor((sec % 3600) / 60);
  const s = sec % 60;
  if (h > 0) {
    return `${h}:${m.toString().padStart(2, '0')}:${s.toString().padStart(2, '0')}`;
  }
  return `${m.toString().padStart(2, '0')}:${s.toString().padStart(2, '0')}`;
}

export function formatTimecode(seconds) {
  if (isNaN(seconds)) return '00:00:00';
  const sec = Math.max(0, seconds);
  const h = Math.floor(sec / 3600);
  const m = Math.floor((sec % 3600) / 60);
  const s = (sec % 60).toFixed(1);
  return `${h.toString().padStart(2, '0')}:${m.toString().padStart(2, '0')}:${s.padStart(4, '0')}`;
}

export function formatMs(seconds) {
  return `${Math.round(seconds * 1000)} ms`;
}
