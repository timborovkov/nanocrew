import { useForm, usePage } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import { STARTERS, switchStarter } from '@/lib/starters';
import type { Profile } from '@/lib/starters';
import type { SharedProps } from '@/lib/types';

/** The nano someone is making, from the starting point they picked. */
export function useNewNano(first: Profile = STARTERS[0]) {
    const { space } = usePage<SharedProps>().props;
    const [starter, setStarter] = useState(first);
    const [photo, setPhoto] = useState<{ file: File; address: string }>();
    const { data, setData, post, transform, processing, errors } = useForm<
        Profile & { photo?: File }
    >(first);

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
            post('/nanos');
        },
    };
}
