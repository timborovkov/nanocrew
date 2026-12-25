import { expect, test } from 'bun:test';

import { wayFor } from '@/lib/install';
import type { Way } from '@/lib/install';

const MAC = 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15';

test('everyone gets the steps for their own browser', () => {
    const cases: [string, number, boolean, Way][] = [
        ['Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) Safari/604.1', 5, true, 'iphone'],
        [`${MAC} Version/18.0 Safari/605.1.15`, 5, true, 'iphone'],
        [`${MAC} Version/18.0 Safari/605.1.15`, 0, true, 'mac'],
        [`${MAC} Chrome/140.0.0.0 Safari/537.36`, 0, true, 'menu'],
        ['Mozilla/5.0 (Linux; Android 15) Chrome/140.0.0.0 Mobile', 5, true, 'menu'],
        ['Mozilla/5.0 (Linux; Android 15) Chrome/140.0.0.0 Mobile', 5, false, 'insecure'],
    ];

    for (const [agent, touches, isSecure, way] of cases) {
        expect(wayFor(agent, touches, isSecure)).toBe(way);
    }
});
