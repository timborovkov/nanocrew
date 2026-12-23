import { Form } from '@inertiajs/react';

import Field from '@/components/Field';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';

interface Props {
    open: boolean;
    onOpenChange: (open: boolean) => void;
}

export default function NewSpace({ open, onOpenChange }: Props) {
    return (
        <Dialog open={open} onOpenChange={onOpenChange}>
            <DialogContent>
                <DialogHeader>
                    <DialogTitle>New space</DialogTitle>
                    <DialogDescription>
                        It has its own nanos and its own memory. Only you are in it until you invite
                        someone.
                    </DialogDescription>
                </DialogHeader>
                <Form
                    action="/spaces"
                    method="post"
                    className="space-y-5"
                    onSuccess={() => onOpenChange(false)}
                >
                    {({ errors, processing }) => (
                        <>
                            <Field label="Name" error={errors.name}>
                                {(control) => (
                                    <Input
                                        {...control}
                                        name="name"
                                        maxLength={60}
                                        autoComplete="off"
                                        required
                                    />
                                )}
                            </Field>
                            <Button type="submit" disabled={processing}>
                                Create space
                            </Button>
                        </>
                    )}
                </Form>
            </DialogContent>
        </Dialog>
    );
}
