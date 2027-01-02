import Attempt from '@/components/Attempt';
import LayoutPart from '@/components/chat/LayoutPart';
import type { Layout } from '@/lib/layouts';

/** An answer that the nano laid out, right where it says it. */
export default function LaidOut({ layout }: { layout: Layout }) {
    return (
        <section
            aria-label="Laid out answer"
            data-from="card"
            data-enter
            className="w-full min-w-0"
        >
            <Attempt
                of={layout.id}
                otherwise={
                    <p className="text-body text-muted-foreground">This answer can’t be shown.</p>
                }
            >
                <LayoutPart part={layout.root} layout={layout.id} />
            </Attempt>
        </section>
    );
}
