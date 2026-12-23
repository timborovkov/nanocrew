import Attempt from '@/components/Attempt';
import ListBlock from '@/components/lists/ListBlock';
import PageCards from '@/components/pages/PageCards';
import PageChart from '@/components/pages/PageChart';
import PageTable from '@/components/pages/PageTable';
import PageText from '@/components/pages/PageText';
import { keyed, revealed } from '@/lib/pages';
import type { Block } from '@/lib/pages';
import type { PageLists } from '@/lib/records';

interface Props {
    blocks: Block[];
    /** Where its pictures are, with a slash at the end. */
    pictures: string;
    /** What its lists hold. Only the page itself has them, not its card in the chat or its link. */
    lists?: PageLists;
}

/** What's on a page, for its owner and for whoever has the link. */
export default function PageBlocks({ blocks, pictures, lists }: Props) {
    return (
        <div className="page-blocks space-y-7">
            {keyed(blocks, ({ kind }) => kind).map(({ key, item: block, index }) => (
                <Attempt
                    key={key}
                    of={block}
                    otherwise={
                        <p className="text-body text-muted-foreground">
                            This part of the page can’t be shown.
                        </p>
                    }
                >
                    <Section block={block} index={index} pictures={pictures} lists={lists} />
                </Attempt>
            ))}
        </div>
    );
}

interface SectionProps extends Omit<Props, 'blocks'> {
    block: Block;
    index: number;
}

function Section({ block, ...rest }: SectionProps) {
    const shown = revealed(block);

    return (
        <section className="space-y-3">
            {'title' in shown && shown.title && (
                <h2 className="break-after-avoid text-heading3 font-semibold break-words">
                    {shown.title}
                </h2>
            )}
            <Shown block={shown} {...rest} />
        </section>
    );
}

function Shown({ block, index, pictures, lists }: SectionProps) {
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
        case 'records':
        case 'totals':
        case 'breakdown':
            return <ListBlock block={block} index={index} lists={lists} />;
        case 'private':
            return (
                <p className="rounded-xl border p-4 text-body text-muted-foreground">
                    This part shows a list that only people in its space can see.
                </p>
            );
        default:
            return null;
    }
}
