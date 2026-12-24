import PageBlocks from '@/components/pages/PageBlocks';
import PageHeading from '@/components/pages/PageHeading';
import type { Block } from '@/lib/pages';
import type { PageLists } from '@/lib/records';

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
            <PageHeading title={title} savedAt={savedAt} />
            <PageBlocks blocks={blocks} pictures={pictures} lists={lists} />
        </article>
    );
}
