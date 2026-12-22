import { Head, Link } from '@inertiajs/react';

import { buttonVariants } from '@/components/ui/button-variants';

export default function ErrorPage({ error }: { error: { status: number; message: string } }) {
    return (
        <main className="flex min-h-dvh flex-col items-center justify-center gap-5 px-6 text-center">
            <Head title={error.message} />
            <h1 className="text-heading2 font-semibold">{error.message}</h1>
            <p className="text-body text-muted-foreground">Error {error.status}</p>
            <Link href="/" className={buttonVariants({ variant: 'secondary' })}>
                Back to your crew
            </Link>
        </main>
    );
}
