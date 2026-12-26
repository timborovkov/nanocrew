import { usePage } from '@inertiajs/react';

import EffortField from '@/components/models/EffortField';
import ModelPicker from '@/components/models/ModelPicker';
import { effortOfAll } from '@/lib/models';
import type { Effort, Nano, SharedProps } from '@/lib/types';

interface Props {
    nano: Nano;
    onEffort: (effort: Effort | null) => void;
}

/** The model one nano uses, and how much it thinks. */
export default function NanoModel({ nano, onEffort }: Props) {
    const { mainModel } = usePage<SharedProps>().props;

    return (
        <>
            <ModelPicker
                label="Model"
                url={`/nanos/${nano.id}/model`}
                connectionId={nano.model_connection_id}
                model={nano.model_name}
                fallback={mainModel?.name ? `Main model (${mainModel.name})` : 'Main model'}
            />
            <EffortField
                effort={nano.effort}
                fallback={effortOfAll(mainModel)}
                onChange={onEffort}
            />
        </>
    );
}
