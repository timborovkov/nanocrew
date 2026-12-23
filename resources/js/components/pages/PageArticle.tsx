import PageBlocks from '@/components/pages/PageBlocks';
import type { Block } from '@/lib/pages';
import type { PageLists } from '@/lib/records';
import { reveal } from '@/lib/reveal';

interface Props {
    title: string;
    savedAt: string;
    blocks: Block[];
    pictures: string;
    lists?: PageLists;
}

export default function PageArticle({ title, savedAt, blocks, pictures, lists }: Props) {
    return (
        <article className="mx-auto w-full max-w-3xl space-y-7 px-5 py-8 md:px-8 print:max-w-none print:p-0">
            <header className="space-y-1">
                <h1 dir="auto" className="text-heading1 font-semibold break-words">
                    {reveal(title)}
                </h1>
                <p className="text-body-sm text-muted-foreground">
                    Updated{' '}
                    <time dateTime={savedAt}>
                        {new Date(savedAt).toLocaleString([], {
                            dateStyle: 'medium',
                            timeStyle: 'short',
                        })}
                    </time>
                </p>
            </header>
            <PageBlocks blocks={blocks} pictures={pictures} lists={lists} />
        </article>
    );
}
