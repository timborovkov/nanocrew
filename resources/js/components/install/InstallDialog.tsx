import InstallGuide from '@/components/install/InstallGuide';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { INSTALLED } from '@/lib/install';

interface Props {
    open: boolean;
    onOpenChange: (open: boolean) => void;
}

/** How to install Nanocrew on whatever this is open on, and from a computer also on a phone. */
export default function InstallDialog({ open, onOpenChange }: Props) {
    return (
        <Dialog open={open} onOpenChange={onOpenChange}>
            <DialogContent size="md">
                <DialogHeader>
                    <DialogTitle>Install Nanocrew</DialogTitle>
                    <DialogDescription>{INSTALLED}</DialogDescription>
                </DialogHeader>
                <InstallGuide isMain />
            </DialogContent>
        </Dialog>
    );
}
