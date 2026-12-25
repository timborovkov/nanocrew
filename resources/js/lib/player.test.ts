import { expect, test } from 'bun:test';

import { playSound, unlock } from '@/lib/player';
import { element, fakePlayer } from '@/lib/player.fake';

test('a tap does not cut off what plays or is paused', async () => {
    const player = fakePlayer();
    const track = playSound('/readings/abc/0', {
        onStart: () => undefined,
        onEnd: () => undefined,
    });

    // Even before the first sound came...
    unlock();
    expect(element.src).toBe('/readings/abc/0');

    await Bun.sleep(1);
    track.pause();
    unlock();
    expect(element.src).toBe('/readings/abc/0');

    track.stop();
    player.remove();
});
