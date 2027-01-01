import { CheckIcon, CopyIcon } from 'lucide-react';
import { useState } from 'react';

import { Button } from '@/components/ui/button';
import { copyText } from '@/lib/clipboard';

/** A prompt for another app, to copy or to read first. */
export default function CopyPrompt({ prompt }: { prompt: string }) {
    const [result, setResult] = useState<'copied' | 'failed'>();

    async function copy() {
        setResult((await copyText(prompt)) ? 'copied' : 'failed');
    }

    return (
        <div className="space-y-2">
            <Button size="lg" variant="secondary" onClick={() => void copy()}>
                {result === 'copied' ? <CheckIcon /> : <CopyIcon />}
                {result === 'copied' ? 'Copied' : 'Copy prompt'}
            </Button>
            <p role="status" className="text-body-sm text-muted-foreground empty:hidden">
                {result === 'failed' && 'That didn’t work. Open the prompt and copy it by hand.'}
            </p>
            <details>
                <summary className="cursor-pointer rounded-md py-1 text-body-sm pointer-coarse:py-2.5 text-muted-foreground outline-none focus-visible:ring-3 focus-visible:ring-ring/50">
                    Read the prompt
                </summary>
                {/* Nothing in it takes focus, so arrow keys need something to scroll... */}
                <pre
                    tabIndex={0}
                    aria-label="Prompt"
                    className="mt-1 max-h-80 overflow-auto rounded-lg border p-4 font-mono text-body-sm break-words whitespace-pre-wrap outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
                >
                    {prompt}
                </pre>
            </details>
        </div>
    );
}
