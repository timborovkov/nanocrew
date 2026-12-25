import { useState } from 'react';

import { Button } from '@/components/ui/button';
import { asImage } from '@/lib/artifacts';
import type { Shown } from '@/lib/artifacts';
import { reveal } from '@/lib/reveal';

interface Props {
    source: string;
    title: string;
    cost: Shown['drawing'];
}

/** A drawing, unless showing it could keep someone from everything around it. */
export default function DrawingImage({ source, title, cost }: Props) {
    const [isWanted, setIsWanted] = useState(false);

    if (cost !== 'easy' && !(cost === 'slow' && isWanted)) {
        return (
            <div className="my-auto flex flex-col items-center gap-4 py-10 text-center text-body text-muted-foreground">
                {cost === 'slow' ? (
                    <>
                        <p>This drawing has a lot in it, so it may take a while.</p>
                        <Button variant="secondary" onClick={() => setIsWanted(true)}>
                            Show it
                        </Button>
                    </>
                ) : (
                    <p>This drawing is too complicated to show.</p>
                )}
            </div>
        );
    }

    return (
        // Most drawings are made for paper, and black lines are gone on a dark page...
        <div data-theme="light" className="my-auto rounded-xl bg-background p-5 md:p-8 print:p-0">
            <img
                src={asImage(source)}
                alt={reveal(title)}
                className="max-h-[70dvh] w-full object-contain print:max-h-none"
            />
        </div>
    );
}
