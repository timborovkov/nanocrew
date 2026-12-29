import { Link, usePage } from '@inertiajs/react';
import { useState } from 'react';
import type { ComponentProps } from 'react';

import ModelPicker from '@/components/models/ModelPicker';
import PlanPictures from '@/components/models/PlanPictures';
import { Button } from '@/components/ui/button';
import { buttonVariants } from '@/components/ui/button-variants';
import { modelJobs } from '@/lib/model-jobs';
import type { Job, JobKey } from '@/lib/model-jobs';
import type { Connection, PictureModel, SharedProps } from '@/lib/types';
import { cn } from '@/lib/utils';

interface Props {
    connections: Connection[];
    pictureModel: PictureModel | null;
    /** Whether models are picked right here. Otherwise each job says where that is. */
    picks?: boolean;
}

/** Where each job has all of its settings. */
const PLACES: Record<JobKey, string> = {
    thinking: '#main-model',
    pictures: '#picture-model',
    dictation: '/settings/voice#dictation',
    aloud: '/settings/voice#aloud',
    talking: '/settings/voice#talking',
};

/** Everything a model can do for someone's nanos, and which one does it now. */
export default function ModelJobs({ connections, pictureModel, picks = false }: Props) {
    const { mainModel, voice } = usePage<SharedProps>().props;
    const jobs = modelJobs({ connections, pictureModel, mainModel, voice });
    const [open, setOpen] = useState<JobKey>();

    return (
        <ul className="divide-y rounded-xl border">
            {jobs.map((job) => (
                <li key={job.key} className="px-4 py-3">
                    <div className="flex items-start gap-4">
                        <div className="min-w-0 flex-1">
                            <h3 className="text-body-sm text-muted-foreground">{job.label}</h3>
                            <p className="text-body font-medium wrap-anywhere">{job.by}</p>
                            <p
                                className={cn(
                                    'mt-0.5 text-body-sm',
                                    job.is_broken ? 'text-destructive' : 'text-muted-foreground',
                                )}
                            >
                                {job.about}
                            </p>
                        </div>
                        {picks && !job.has_no_model ? (
                            <Button
                                variant="ghost"
                                className="-mr-2.5"
                                aria-expanded={open === job.key}
                                aria-label={`Change ${job.label.toLowerCase()}`}
                                onClick={() => setOpen(open === job.key ? undefined : job.key)}
                            >
                                {open === job.key ? 'Done' : 'Change'}
                            </Button>
                        ) : (
                            <Place job={job} />
                        )}
                    </div>
                    {job.key === 'pictures' && pictureModel?.need === 'sign_in' && (
                        <div className="mt-3">
                            <PlanPictures model={pictureModel} />
                        </div>
                    )}
                    {picks && !job.has_no_model && open === job.key && (
                        <div className="mt-3 space-y-3">
                            <JobPicker job={job} pictureModel={pictureModel} />
                            {job.terms && (
                                <p className="text-body-sm text-muted-foreground">{job.terms}</p>
                            )}
                        </div>
                    )}
                </li>
            ))}
        </ul>
    );
}

function Place({ job: { key, label } }: { job: Job }) {
    const place = PLACES[key];
    const look = {
        className: buttonVariants({ variant: 'ghost', className: '-mr-2.5' }),
        'aria-label': `Change ${label.toLowerCase()}`,
    };

    return place.startsWith('#') ? (
        <a href={place} {...look}>
            Change
        </a>
    ) : (
        <Link href={place} {...look}>
            Change
        </Link>
    );
}

interface JobPickerProps {
    job: Job;
    pictureModel: PictureModel | null;
}

function JobPicker({ job, pictureModel }: JobPickerProps) {
    const { mainModel, voice } = usePage<SharedProps>().props;
    const pickers: Record<JobKey, ComponentProps<typeof ModelPicker>> = {
        thinking: {
            label: 'Model',
            url: '/settings/main-model',
            connectionId: mainModel?.connection_id ?? null,
            model: mainModel?.connection_id ? mainModel.name : null,
            fallback: mainModel?.server ? `This server’s default (${mainModel.server})` : 'None',
        },
        pictures: {
            label: 'Model',
            url: '/settings/picture-model',
            groups: 'pictureGroups',
            connectionId: pictureModel?.connection_id ?? null,
            model: pictureModel?.name ?? null,
            fallback: 'None',
        },
        dictation: {
            label: 'Model',
            url: '/settings/voice/model',
            groups: 'listenerGroups',
            ...pickedOf(voice?.listener, voice?.gone),
            fallback: 'Automatic',
        },
        aloud: {
            label: 'Model',
            url: '/settings/voice/speaker',
            groups: 'speakerGroups',
            ...pickedOf(voice?.aloud.speaker, voice?.aloud.gone),
            fallback: 'Automatic',
        },
        talking: {
            label: 'Real-time model',
            url: '/settings/voice/live',
            groups: 'liveGroups',
            connectionId: voice?.live.model?.connection_id ?? null,
            model: voice?.live.model?.model ?? voice?.live.gone ?? null,
            fallback: 'None: use the two above',
        },
    };

    return <ModelPicker {...pickers[job.key]} />;
}

type Picked = NonNullable<SharedProps['voice']>['listener'];

function pickedOf(model: Picked | undefined, gone: string | null | undefined) {
    return {
        connectionId: model?.picked ? model.connection_id : null,
        model: model?.picked ? model.model : (gone ?? null),
    };
}
