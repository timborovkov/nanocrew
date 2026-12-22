import { Link, usePage } from '@inertiajs/react';

import { hasModel } from '@/lib/models';
import type { Nano, SharedProps } from '@/lib/types';

/** Points to the settings while there's no model to think with. */
export default function ModelHint({ nano }: { nano?: Nano }) {
    const { mainModel } = usePage<SharedProps>().props;

    if (hasModel(mainModel, nano)) {
        return null;
    }

    return (
        <p className="px-4 py-2 text-center text-body-sm text-muted-foreground">
            Nanos need a model to think with.{' '}
            <Link href="/settings/models" className="text-foreground underline underline-offset-4">
                Choose one
            </Link>
        </p>
    );
}
