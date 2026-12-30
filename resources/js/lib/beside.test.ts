import { expect, test } from 'bun:test';

import { besideAddress, fileAt } from '@/lib/beside';

test('what opens beside a chat takes the place of what was there', () => {
    expect(besideAddress('/nanos/1?subagent=2#x', { subagent: 3 })).toBe('/nanos/1?subagent=3');
    expect(besideAddress('/nanos/1?artifact=2&revision=3', { upload: 4 })).toBe(
        '/nanos/1?upload=4',
    );
    expect(besideAddress('/groups/1?subagent=2')).toBe('/groups/1');
});

test('fileAt tells the files of nanos from those of groups', () => {
    expect(fileAt('/nanos/1/uploads/23')).toEqual({ upload: 23 });
    expect(fileAt('/groups/4/files/5')).toEqual({ shared: 5 });
    expect(fileAt('/nanos/1/given/6')).toEqual({ shared: 6 });
    expect(fileAt('blob:http://localhost/1')).toBeUndefined();
    expect(fileAt('https://elsewhere.example/nanos/1/uploads/23')).toBeUndefined();
});
