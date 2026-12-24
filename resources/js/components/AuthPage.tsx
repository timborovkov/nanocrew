import { Head } from '@inertiajs/react';
import type { ReactNode } from 'react';

import Logo from '@/components/Logo';

interface Props {
    title: string;
    /** What the browser's tab says, where the title alone wouldn't tell enough. */
    tab?: string;
    children: ReactNode;
}

export default function AuthPage({ title, tab = title, children }: Props) {
    return (
        <main className="mx-auto flex min-h-dvh max-w-sm flex-col justify-center gap-8 px-5 py-12">
            <Head title={tab} />
            <div className="space-y-8">
                <Logo />
                <h1 className="text-heading1 font-semibold">{title}</h1>
            </div>
            {children}
        </main>
    );
}
