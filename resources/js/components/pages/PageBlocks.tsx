import Attempt from '@/components/Attempt';
import PageCards from '@/components/pages/PageCards';
import PageChart from '@/components/pages/PageChart';
import PageTable from '@/components/pages/PageTable';
import PageText from '@/components/pages/PageText';
import { keyed, revealed } from '@/lib/pages';
import type { Block } from '@/lib/pages';

interface Props {
    blocks: Block[];
    /** Where its pictures are, with a slash at the end. */
    pictures: string;
}

/** What's on a page, for its owner and for whoever has the link. */
export default function PageBlocks({ blocks, pictures }: Props) {
    return (
        <div className="page-blocks space-y-7">
            {keyed(blocks, ({ kind }) => kind).map(({ key, item: block }) => (
                <Attempt
                    key={key}
                    of={block}
                    otherwise={
                        <p className="text-body text-muted-foreground">
                            This part of the page can’t be shown.
                        </p>
                    }
                >
                    <Section block={block} pictures={pictures} />
                </Attempt>
            ))}
        </div>
    );
}

function Section({ block, pictures }: { block: Block; pictures: string }) {
    const shown = revealed(block);

    return (
        <section className="space-y-3">
            {'title' in shown && shown.title && (
                <h2 className="break-after-avoid text-heading3 font-semibold break-words">
                    {shown.title}
                </h2>
            )}
            <Shown block={shown} pictures={pictures} />
        </section>
    );
}

function Shown({ block, pictures }: { block: Block; pictures: string }) {
    switch (block.kind) {
        case 'text':
            return <PageText text={block.text} />;
        case 'table':
            return (
                <PageTable
                    name={block.title ?? undefined}
                    columns={block.columns}
                    rows={block.rows}
                />
            );
        case 'chart':
            return <PageChart chart={block} />;
        case 'cards':
            return <PageCards cards={block.cards} />;
        case 'picture':
            return (
                <figure className="break-inside-avoid space-y-2">
                    <img
                        src={pictures + encodeURIComponent(block.picture)}
                        alt={block.alt}
                        width={block.width}
                        height={block.height}
                        className="h-auto max-w-full rounded-xl"
                    />
                    {block.caption && (
                        <figcaption className="text-body-sm break-words text-muted-foreground">
                            {block.caption}
                        </figcaption>
                    )}
                </figure>
            );
        default:
            return null;
    }
}
