import { endText } from '@/lib/ends';
import type { End } from '@/lib/types';

/** When a key ends, which stands out once that's near. `of` names it, where nothing around does. */
export default function EndNote({ end, of }: { end: End; of?: string }) {
    return <span className={end.soon ? 'text-warning' : undefined}>{endText(end, of)}</span>;
}
