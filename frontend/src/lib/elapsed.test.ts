import { describe, expect, it } from 'vitest';
import { formatElapsedMinutes } from './elapsed';

describe('formatElapsedMinutes', () => {
  it.each([
    [0, '0m'],
    [59, '59m'],
    [60, '1h'],
    [185, '3h 5m'],
    [1440, '1d'],
    [3120, '2d 4h'],
  ])('formats %i minutes as %s', (minutes, expected) => {
    expect(formatElapsedMinutes(minutes)).toBe(expected);
  });
});
