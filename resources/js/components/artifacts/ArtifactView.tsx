import SourceText from '@/components/artifacts/SourceText';
import PageArticle from '@/components/pages/PageArticle';
import PageHeading from '@/components/pages/PageHeading';
import PageText from '@/components/pages/PageText';
import { asImage } from '@/lib/artifacts';
import type { Kind, Shown } from '@/lib/artifacts';
import type { PageLists } from '@/lib/records';
import { reveal } from '@/lib/reveal';

interface Props {
    kind: Kind;
    title: string;
    /** What code is written in. */
    language: string | null;
    shown: Omit<Shown, 'number'>;
    /** Where a page's pictures are, with a slash at the end. */
    pictures: string;
    lists?: PageLists;
    /** Whether to show what a document or a drawing is made of. */
    asCode?: boolean;
    /** Whether the title isn't anywhere else on the screen. */
    alone?: boolean;
}

/**
 * What a nano made, for people with its nano and for whoever has the link. Nothing here ever puts a
 * nano's markup on the page: text goes through `PageText`, and a drawing is only shown as an image.
 */
export default function ArtifactView(props: Props) {
    const { kind, title, language, shown, pictures, lists, asCode = false, alone = false } = props;
    const { source, blocks, saved_at: savedAt } = shown;

    if (kind === 'page') {
        return (
            <PageArticle
                title={title}
                savedAt={savedAt}
                blocks={blocks}
                pictures={pictures}
                lists={lists}
            />
        );
    }

    const text = source ?? '';
    const heading = alone && <PageHeading title={title} savedAt={savedAt} />;

    if (kind === 'code' || asCode) {
        return (
            <>
                {heading && <div className="px-5 pt-8 md:px-8">{heading}</div>}
                <SourceText
                    source={text}
                    language={kind === 'code' ? language : kind === 'drawing' ? 'svg' : 'markdown'}
                    wraps={kind !== 'code'}
                />
            </>
        );
    }

    if (kind === 'drawing') {
        return (
            <div className="mx-auto flex min-h-full max-w-5xl flex-col gap-7 p-5 md:p-8 print:p-0">
                {heading}
                {/* Most drawings are made for paper, and black lines are gone on a dark page... */}
                <div
                    data-theme="light"
                    className="my-auto rounded-xl bg-background p-5 md:p-8 print:p-0"
                >
                    <img
                        src={asImage(text)}
                        alt={reveal(title)}
                        className="max-h-[70dvh] w-full object-contain print:max-h-none"
                    />
                </div>
            </div>
        );
    }

    return (
        <article className="mx-auto w-full max-w-3xl space-y-7 px-5 py-8 md:px-8 print:max-w-none print:p-0">
            {/* Most letters and reports have a title of their own already... */}
            {!/^\s*# /.test(text) && heading}
            <PageText text={text} title={alone ? 'h1' : 'h2'} />
        </article>
    );
}
