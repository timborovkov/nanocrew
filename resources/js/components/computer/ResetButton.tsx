import { usePage } from '@inertiajs/react';

import ConfirmButton from '@/components/ConfirmButton';
import type { Nano } from '@/lib/types';

interface Props {
    nano: Nano;
    disabled: boolean;
    onConfirm: () => void;
}

export default function ResetButton({ nano, disabled, onConfirm }: Props) {
    const { isShared } = usePage<{ isShared: boolean }>().props;

    return (
        <ConfirmButton
            label="Reset"
            title={`Reset ${nano.name}’s computer?`}
            action="Reset computer"
            disabled={disabled}
            onConfirm={onConfirm}
        >
            This deletes every file on it, everything installed on it, and its screenshots and
            videos. Its browser and tools are signed out. Its chat and memory stay.
            {isShared && ' That’s for everyone in the space, not only you.'}
        </ConfirmButton>
    );
}
