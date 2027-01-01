import { Link, usePage } from '@inertiajs/react';
import type { ComponentProps } from 'react';

import { besideChat, fullScreen } from '@/lib/artifacts';
import type { Nano } from '@/lib/types';

interface Props extends Omit<ComponentProps<typeof Link>, 'href' | 'id'> {
    id: number;
    /** Whether it's another nano's, which never opens beside this one's chat. */
    isOthers?: boolean;
}

/** Opens an artifact beside its nano's chat if that's on the screen, and otherwise on its own. */
export default function ArtifactLink({ id, isOthers = false, ...rest }: Props) {
    const { component, props } = usePage<{ nano?: Nano }>();

    return component === 'Nanos/Show' && props.nano && !isOthers ? (
        <Link
            {...rest}
            href={besideChat(props.nano.id, id)}
            // It takes the place of a subagent, a file or a pull request...
            only={[
                'artifact',
                'views',
                'artifactData',
                'artifactProblems',
                'artifactComments',
                'subagent',
                'openedCoding',
                'openedFile',
                'pull',
            ]}
            preserveState
            preserveScroll
        />
    ) : (
        <Link {...rest} href={fullScreen(id)} />
    );
}
