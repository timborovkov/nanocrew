import { useForm, usePage } from '@inertiajs/react';
import { useEffect, useState } from 'react';
import type { FormEvent } from 'react';

import { forgetNewNano, keepNewNano, readNewNano } from '@/lib/new-nano-draft';
import { STARTERS, switchStarter } from '@/lib/starters';
import type { Profile } from '@/lib/starters';
import type { SharedProps } from '@/lib/types';

/**
 * The nano someone is making, from the starting point they picked. With `keeps`, what they did is there
 * again when they come back.
 */
export function useNewNano(first: Profile = STARTERS[0], { keeps = false } = {}) {
    const { space } = usePage<SharedProps>().props;
    const [begun] = useState(() => (keeps ? readNewNano() : undefined));
    const [starter, setStarter] = useState(begun?.starter ?? first);
    const [photo, setPhoto] = useState(begun?.photo);
    const { data, setData, post, transform, processing, errors } = useForm<
        Profile & { photo?: File }
    >(begun?.profile ?? first);

    useEffect(() => {
        if (keeps) {
            keepNewNano({ profile: data, starter, photo }, first);
        }
    }, [data, first, keeps, photo, starter]);

    return {
        data,
        setData,
        processing,
        errors,
        starter,
        pick: (next: Profile) => {
            setData(switchStarter(data, starter, next));
            setStarter(next);
        },
        photo: photo?.address,
        setPhoto: (file: File | undefined) =>
            setPhoto(file && { file, address: URL.createObjectURL(file) }),
        create: (event: FormEvent) => {
            event.preventDefault();
            transform((profile) => ({
                ...profile,
                space_id: space.id,
                ...(photo && { photo: photo.file }),
            }));
            post('/nanos', { onSuccess: forgetNewNano });
        },
    };
}
