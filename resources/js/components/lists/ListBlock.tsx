import { useState } from 'react';

import RecordForm from '@/components/lists/RecordForm';
import Records from '@/components/lists/Records';
import PageCards from '@/components/pages/PageCards';
import PageChart from '@/components/pages/PageChart';
import type { Block } from '@/lib/pages';
import { asChart, figureCards } from '@/lib/records';
import type { ListField, PageLists, Spot } from '@/lib/records';

interface Props {
    block: Extract<Block, { kind: 'records' } | { kind: 'totals' } | { kind: 'breakdown' }>;
    index: number;
    lists?: PageLists;
}

/** A part of a page that shows a list, with what's in it right now. */
export default function ListBlock({ block, index, lists }: Props) {
    const view = lists?.views.find((one) => one.block === index);

    if (!lists) {
        return <Note>A list. Open the page to use it.</Note>;
    }

    if (!view?.list) {
        return <Note>The list this showed was deleted.</Note>;
    }

    const spot = { page: lists.page, revision: lists.revision, block: index };

    if (block.kind === 'totals') {
        return <PageCards cards={figureCards(view.totals)} />;
    }

    if (block.kind === 'breakdown') {
        return view.breakdown && view.breakdown.labels.length > 0 ? (
            <PageChart chart={asChart(block.title, view.breakdown)} />
        ) : (
            <Note>Nothing to show yet.</Note>
        );
    }

    if (block.view === 'form') {
        return view.can.includes('add') ? (
            <AddForm spot={spot} fields={view.fields} />
        ) : (
            <Note>Only the newest version of this page can be used.</Note>
        );
    }

    return (
        <Records
            view={view}
            spot={spot}
            board={block.view === 'board' ? block.group_by : null}
            name={block.title ?? undefined}
        />
    );
}

function Note({ children }: { children: string }) {
    return <p className="rounded-xl border p-4 text-body text-muted-foreground">{children}</p>;
}

function AddForm({ spot, fields }: { spot: Spot; fields: ListField[] }) {
    const [added, setAdded] = useState(0);

    return (
        <div className="rounded-xl border p-4 print:hidden">
            <RecordForm spot={spot} fields={fields} onDone={() => setAdded(added + 1)} />
            <p role="status" className="text-body-sm text-muted-foreground">
                {added > 0 && `Added ${added === 1 ? 'one' : added} so far.`}
            </p>
        </div>
    );
}
