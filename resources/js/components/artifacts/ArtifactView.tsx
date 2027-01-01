import type { ReactNode } from 'react';

import DrawingImage from '@/components/artifacts/DrawingImage';
import HtmlFrame from '@/components/artifacts/HtmlFrame';
import MissingLibraries from '@/components/artifacts/MissingLibraries';
import SheetView from '@/components/artifacts/SheetView';
import SourceText from '@/components/artifacts/SourceText';
import PageArticle from '@/components/pages/PageArticle';
import PageHeading from '@/components/pages/PageHeading';
import PageText from '@/components/pages/PageText';
import { withPictures } from '@/lib/artifacts';
import type { Kind, Shown } from '@/lib/artifacts';
import type { Memory } from '@/lib/artifact-data';
import type { PageLists } from '@/lib/records';
import type { Editing } from '@/lib/sheets';

interface Props {
    kind: Kind;
    title: string;
    /** What code is written in. */
    language: string | null;
    shown: Omit<Shown, 'number'>;
    /** Where a page's pictures are, with a slash at the end. */
    pictures: string;
    lists?: PageLists;
    /** What HTML remembers. Without it, nothing is saved, as for someone with the link. */
    memory?: Memory;
    /** Where the cells of a spreadsheet are saved. Without it, nobody can change one here. */
    editing?: Editing;
    /** Whether to show what a document, a drawing or HTML is made of. */
    asCode?: boolean;
    /** Whether the title isn't anywhere else on the screen. */
    alone?: boolean;
}

/** What there is to see when someone asks for the code. */
const MADE_OF = { document: 'markdown', drawing: 'svg', html: 'html', sheet: 'json' };

/**
 * What a nano made, for people with its nano and for whoever has the link. Nothing here ever puts a
 * nano's markup on the page: text goes through `PageText`, and a drawing is only shown as an image, and HTML
 * only in a frame that keeps it apart.
 */
export default function ArtifactView(props: Props) {
    const { kind, title, language, shown, pictures, lists, memory, editing } = props;
    const { asCode = false, alone = false } = props;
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
                    language={kind === 'code' ? language : MADE_OF[kind]}
                    wraps={kind === 'document' || kind === 'drawing'}
                />
            </>
        );
    }

    if (kind === 'html') {
        // Another version starts afresh. It has a title of its own...
        return (
            <Filling>
                {shown.misses_libraries && <MissingLibraries alone={alone} />}
                <HtmlFrame
                    key={text}
                    id={pictures}
                    source={withPictures(text, shown.inlined)}
                    title={title}
                    memory={memory}
                />
            </Filling>
        );
    }

    if (kind === 'sheet') {
        return (
            <Filling>
                <SheetView source={text} title={title} editing={editing} heading={heading} />
            </Filling>
        );
    }

    if (kind === 'drawing') {
        return (
            <div className="mx-auto flex min-h-full max-w-5xl flex-col gap-7 p-5 md:p-8 print:p-0">
                {heading}
                <DrawingImage source={text} title={title} canShow={shown.can_show} />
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

/** Takes all the room there is, for what scrolls by itself. */
function Filling({ children }: { children: ReactNode }) {
    return <div className="flex h-full min-h-0 flex-1 flex-col print:h-auto">{children}</div>;
}
