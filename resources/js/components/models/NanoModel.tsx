import { usePage } from '@inertiajs/react';

import ModelPicker from '@/components/models/ModelPicker';
import type { Nano, SharedProps } from '@/lib/types';

/** The model one nano uses. */
export default function NanoModel({ nano }: { nano: Nano }) {
    const { mainModel } = usePage<SharedProps>().props;

    return (
        <ModelPicker
            label="Model"
            url={`/nanos/${nano.id}/model`}
            connectionId={nano.model_connection_id}
            model={nano.model_name}
            fallback={mainModel?.name ? `Main model (${mainModel.name})` : 'Main model'}
        />
    );
}
