import {
    AlertDialog,
    AlertDialogAction,
    AlertDialogCancel,
    AlertDialogContent,
    AlertDialogDescription,
    AlertDialogFooter,
    AlertDialogHeader,
    AlertDialogTitle,
    AlertDialogTrigger,
} from '@/components/ui/alert-dialog';
import { Button } from '@/components/ui/button';
import { switchWarning } from '@/lib/places';
import type { PlaceCard } from '@/lib/types';

interface Props {
    from: PlaceCard;
    to: PlaceCard;
    disabled: boolean;
    onConfirm: () => void;
}

/** Gives nanos their computers in another place, after saying what happens to their files. */
export default function SwitchButton({ from, to, disabled, onConfirm }: Props) {
    return (
        <AlertDialog>
            <AlertDialogTrigger render={<Button size="sm" disabled={disabled} />}>
                Use this
            </AlertDialogTrigger>
            <AlertDialogContent>
                <AlertDialogHeader>
                    <AlertDialogTitle>Use {to.name} for every nano?</AlertDialogTitle>
                    <AlertDialogDescription>{switchWarning(from, to)}</AlertDialogDescription>
                </AlertDialogHeader>
                <AlertDialogFooter>
                    <AlertDialogCancel>Cancel</AlertDialogCancel>
                    <AlertDialogAction onClick={onConfirm}>Switch</AlertDialogAction>
                </AlertDialogFooter>
            </AlertDialogContent>
        </AlertDialog>
    );
}
