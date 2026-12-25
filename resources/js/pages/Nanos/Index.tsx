import { Head, Link, usePage } from '@inertiajs/react';

import { Mark } from '@/components/Logo';
import ModelHint from '@/components/models/ModelHint';
import { ShowSidebar } from '@/components/SidebarButton';
import { buttonVariants } from '@/components/ui/button-variants';
import type { SharedProps } from '@/lib/types';

export default function Index() {
    const { crew } = usePage<SharedProps>().props;

    return (
        <div className="flex h-full flex-col items-center justify-center gap-4 px-6 text-center">
            <Head title="Your crew" />
            <ShowSidebar className="absolute top-3 left-2" />
            {crew.length === 0 && <Mark className="mb-2 size-12" />}
            <h1 className="text-heading2 font-semibold">
                {crew.length === 0 ? 'Start your crew' : 'Pick a nano to talk to'}
            </h1>
            <p className="max-w-sm text-body text-muted-foreground">
                Each nano has one job, its own memory and its own computer.
            </p>
            <div className="flex flex-wrap justify-center gap-2">
                <Link href="/nanos/new" className={buttonVariants({ size: 'lg' })}>
                    New nano
                </Link>
                <Link
                    href="/import"
                    className={buttonVariants({ size: 'lg', variant: 'secondary' })}
                >
                    Import
                </Link>
            </div>
            <ModelHint />
        </div>
    );
}
