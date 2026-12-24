/** `20m`, `3h`, `3h 5m`, `2d 4h` from whole minutes. */
export function formatElapsedMinutes(minutes: number): string {
  if (minutes < 60) return `${minutes}m`;
  const hours = Math.floor(minutes / 60);
  const [major, minor] = hours < 24
    ? [`${hours}h`, minutes % 60 ? `${minutes % 60}m` : '']
    : [`${Math.floor(hours / 24)}d`, hours % 24 ? `${hours % 24}h` : ''];
  return minor ? `${major} ${minor}` : major;
}
