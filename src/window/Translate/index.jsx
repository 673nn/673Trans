import { readDir, BaseDirectory, readTextFile, exists } from '@tauri-apps/api/fs';
import { DragDropContext, Draggable, Droppable } from 'react-beautiful-dnd';
import { appWindow, currentMonitor, LogicalSize } from '@tauri-apps/api/window';
import { appConfigDir, join } from '@tauri-apps/api/path';
import { convertFileSrc } from '@tauri-apps/api/tauri';
import { Spacer, Button } from '@nextui-org/react';
import { AiFillCloseCircle } from 'react-icons/ai';
import React, { useState, useEffect, useRef } from 'react';
import { listen } from '@tauri-apps/api/event';
import { BsPinFill } from 'react-icons/bs';

import LanguageArea from './components/LanguageArea';
import SourceArea from './components/SourceArea';
import TargetArea, { DisabledServiceRow } from './components/TargetArea';
import { windowTypeAtom } from './components/SourceArea';
import { useAtomValue } from 'jotai';
import { osType } from '../../utils/env';
import { useConfig } from '../../hooks';
import { store } from '../../utils/store';
import { info } from 'tauri-plugin-log-api';

let blurTimeout = null;
let resizeTimeout = null;
let moveTimeout = null;
let autoSizeTimeout = null;

// Live values the (module level) blur handler needs
const blurState = { pined: false, closeSelection: true, closeInput: false, windowType: '[SELECTION_TRANSLATE]' };

void listen('tauri://blur', () => {
    if (appWindow.label !== 'translate') return;
    if (blurTimeout) {
        clearTimeout(blurTimeout);
    }
    info('Blur');
    // Wait 100ms before closing: on Windows dragging the window blurs and re-focuses it at once
    blurTimeout = setTimeout(async () => {
        if (blurState.pined) return;
        const isInput = blurState.windowType === '[INPUT_TRANSLATE]';
        if (isInput ? blurState.closeInput : blurState.closeSelection) {
            info('Confirm Blur');
            await appWindow.close();
        }
    }, 100);
});

// Focus / move cancel a close that is about to happen
void listen('tauri://focus', () => {
    info('Focus');
    if (blurTimeout) {
        info('Cancel Close');
        clearTimeout(blurTimeout);
    }
});
void listen('tauri://move', () => {
    info('Move');
    if (blurTimeout) {
        info('Cancel Close');
        clearTimeout(blurTimeout);
    }
});

export default function Translate() {
    const [closeOnBlur] = useConfig('translate_close_on_blur', true);
    const [inputCloseOnBlur] = useConfig('translate_input_close_on_blur', false);
    const [alwaysOnTop] = useConfig('translate_always_on_top', false);
    const [autoSize] = useConfig('translate_auto_size', false);
    const [inputPosition] = useConfig('translate_input_position', 'center');
    const [selectPosition] = useConfig('translate_select_position', 'mouse');
    const windowType = useAtomValue(windowTypeAtom);
    const contentRef = useRef(null);
    // The last position is saved when either kind of window uses it
    const windowPosition = inputPosition === 'pre_state' || selectPosition === 'pre_state' ? 'pre_state' : null;
    const [rememberWindowSize] = useConfig('translate_remember_window_size', false);
    const [translateServiceInstanceList, setTranslateServiceInstanceList] = useConfig('translate_service_list', ['google']);
    const [recognizeServiceInstanceList] = useConfig('recognize_service_list', ['system', 'tesseract']);
    const [ttsServiceInstanceList] = useConfig('tts_service_list', ['local_tts']);
    const [collectionServiceInstanceList] = useConfig('collection_service_list', []);
    const [hideLanguageConfig] = useConfig('translate_hide_language', false);
    // The language bar is only hidden for selected text / screenshots, never for typed text
    const hideLanguage = hideLanguageConfig && windowType !== '[INPUT_TRANSLATE]';
    const [pined, setPined] = useState(false);
    const [pluginList, setPluginList] = useState(null);
    const [serviceInstanceConfigMap, setServiceInstanceConfigMap] = useState(null);
    const reorder = (list, startIndex, endIndex) => {
        const result = Array.from(list);
        const [removed] = result.splice(startIndex, 1);
        result.splice(endIndex, 0, removed);
        return result;
    };

    const onDragEnd = async (result) => {
        if (!result.destination) return;
        const items = reorder(translateServiceInstanceList, result.source.index, result.destination.index);
        setTranslateServiceInstanceList(items);
    };
    // Keep the blur handler's view of the settings up to date
    useEffect(() => {
        blurState.closeSelection = closeOnBlur ?? true;
        blurState.closeInput = inputCloseOnBlur ?? false;
        blurState.windowType = windowType;
    }, [closeOnBlur, inputCloseOnBlur, windowType]);
    // Pinned by default
    useEffect(() => {
        if (alwaysOnTop !== null && alwaysOnTop) {
            appWindow.setAlwaysOnTop(true);
            blurState.pined = true;
            setPined(true);
        }
    }, [alwaysOnTop]);
    // Fit the window height to its content (width stays as you set it)
    useEffect(() => {
        if (!autoSize || !contentRef.current) return;
        const fit = () => {
            if (autoSizeTimeout) clearTimeout(autoSizeTimeout);
            autoSizeTimeout = setTimeout(async () => {
                try {
                    const el = contentRef.current;
                    if (!el) return;
                    const monitor = await currentMonitor();
                    const factor = monitor.scaleFactor;
                    const size = (await appWindow.innerSize()).toLogical(factor);
                    const maxH = Math.floor(monitor.size.height / factor) * 0.9;
                    const wanted = Math.min(Math.max(el.scrollHeight + 44, 160), maxH);
                    if (Math.abs(wanted - size.height) > 3) {
                        await appWindow.setSize(new LogicalSize(size.width, Math.round(wanted)));
                    }
                } catch {}
            }, 80);
        };
        const observer = new ResizeObserver(fit);
        observer.observe(contentRef.current);
        fit();
        return () => {
            observer.disconnect();
        };
    }, [autoSize, pluginList, serviceInstanceConfigMap]);
    // 保存窗口位置
    useEffect(() => {
        if (windowPosition !== null && windowPosition === 'pre_state') {
            const unlistenMove = listen('tauri://move', async () => {
                if (moveTimeout) {
                    clearTimeout(moveTimeout);
                }
                moveTimeout = setTimeout(async () => {
                    if (appWindow.label === 'translate') {
                        let position = await appWindow.outerPosition();
                        const monitor = await currentMonitor();
                        const factor = monitor.scaleFactor;
                        position = position.toLogical(factor);
                        await store.set('translate_window_position_x', parseInt(position.x));
                        await store.set('translate_window_position_y', parseInt(position.y));
                        await store.save();
                    }
                }, 100);
            });
            return () => {
                unlistenMove.then((f) => {
                    f();
                });
            };
        }
    }, [windowPosition]);
    // 保存窗口大小
    useEffect(() => {
        if (rememberWindowSize !== null && rememberWindowSize) {
            const unlistenResize = listen('tauri://resize', async () => {
                if (resizeTimeout) {
                    clearTimeout(resizeTimeout);
                }
                resizeTimeout = setTimeout(async () => {
                    if (appWindow.label === 'translate') {
                        let size = await appWindow.outerSize();
                        const monitor = await currentMonitor();
                        const factor = monitor.scaleFactor;
                        size = size.toLogical(factor);
                        await store.set('translate_window_height', parseInt(size.height));
                        await store.set('translate_window_width', parseInt(size.width));
                        await store.save();
                    }
                }, 100);
            });
            return () => {
                unlistenResize.then((f) => {
                    f();
                });
            };
        }
    }, [rememberWindowSize]);

    const loadPluginList = async () => {
        const serviceTypeList = ['translate', 'tts', 'recognize', 'collection'];
        let temp = {};
        for (const serviceType of serviceTypeList) {
            temp[serviceType] = {};
            if (await exists(`plugins/${serviceType}`, { dir: BaseDirectory.AppConfig })) {
                const plugins = await readDir(`plugins/${serviceType}`, { dir: BaseDirectory.AppConfig });
                for (const plugin of plugins) {
                    const infoStr = await readTextFile(`plugins/${serviceType}/${plugin.name}/info.json`, {
                        dir: BaseDirectory.AppConfig,
                    });
                    let pluginInfo = JSON.parse(infoStr);
                    if ('icon' in pluginInfo) {
                        const appConfigDirPath = await appConfigDir();
                        const iconPath = await join(
                            appConfigDirPath,
                            `/plugins/${serviceType}/${plugin.name}/${pluginInfo.icon}`
                        );
                        pluginInfo.icon = convertFileSrc(iconPath);
                    }
                    temp[serviceType][plugin.name] = pluginInfo;
                }
            }
        }
        setPluginList({ ...temp });
    };

    useEffect(() => {
        loadPluginList();
        const unlistenReload = listen('reload_plugin_list', loadPluginList);
        return () => {
            unlistenReload.then((f) => f());
        };
    }, []);

    // Power button on a service card: same switch as Config > Services (`enable` in its config)
    const toggleService = async (key, enable) => {
        const cfg = { ...((await store.get(key)) ?? {}), enable };
        await store.set(key, cfg);
        await store.save();
        setServiceInstanceConfigMap((m) => ({ ...m, [key]: cfg }));
    };

    const loadServiceInstanceConfigMap = async () => {
        const config = {};
        for (const serviceInstanceKey of translateServiceInstanceList) {
            config[serviceInstanceKey] = (await store.get(serviceInstanceKey)) ?? {};
        }
        for (const serviceInstanceKey of recognizeServiceInstanceList) {
            config[serviceInstanceKey] = (await store.get(serviceInstanceKey)) ?? {};
        }
        for (const serviceInstanceKey of ttsServiceInstanceList) {
            config[serviceInstanceKey] = (await store.get(serviceInstanceKey)) ?? {};
        }
        for (const serviceInstanceKey of collectionServiceInstanceList) {
            config[serviceInstanceKey] = (await store.get(serviceInstanceKey)) ?? {};
        }
        setServiceInstanceConfigMap({ ...config });
    };
    useEffect(() => {
        if (
            translateServiceInstanceList !== null &&
            recognizeServiceInstanceList !== null &&
            ttsServiceInstanceList !== null &&
            collectionServiceInstanceList !== null
        ) {
            loadServiceInstanceConfigMap();
        }
    }, [
        translateServiceInstanceList,
        recognizeServiceInstanceList,
        ttsServiceInstanceList,
        collectionServiceInstanceList,
    ]);

    return (
        pluginList && (
            <div
                className={`bg-background h-screen w-screen ${
                    osType === 'Linux' && 'rounded-[10px] border-1 border-default-100'
                }`}
            >
                <div
                    className='fixed top-[5px] left-[5px] right-[5px] h-[30px]'
                    data-tauri-drag-region='true'
                />
                <div className={`h-[35px] w-full flex ${osType === 'Darwin' ? 'justify-end' : 'justify-between'}`}>
                    <Button
                        isIconOnly
                        size='sm'
                        variant='flat'
                        disableAnimation
                        className='my-auto bg-transparent'
                        onPress={() => {
                            blurState.pined = !pined;
                            appWindow.setAlwaysOnTop(!pined);
                            setPined(!pined);
                        }}
                    >
                        <BsPinFill className={`text-[20px] ${pined ? 'text-primary' : 'text-default-400'}`} />
                    </Button>
                    <Button
                        isIconOnly
                        size='sm'
                        variant='flat'
                        disableAnimation
                        className={`my-auto ${osType === 'Darwin' && 'hidden'} bg-transparent`}
                        onPress={() => {
                            void appWindow.close();
                        }}
                    >
                        <AiFillCloseCircle className='text-[20px] text-default-400' />
                    </Button>
                </div>
                <div className={`${osType === 'Linux' ? 'h-[calc(100vh-37px)]' : 'h-[calc(100vh-35px)]'} px-[8px]`}>
                    <div className='h-full overflow-y-auto'>
                        <div ref={contentRef}>
                            <div>
                                {serviceInstanceConfigMap !== null && (
                                    <SourceArea
                                        pluginList={pluginList}
                                        serviceInstanceConfigMap={serviceInstanceConfigMap}
                                    />
                                )}
                            </div>
                            <div className={`${hideLanguage && 'hidden'}`}>
                                <LanguageArea />
                                <Spacer y={2} />
                            </div>
                            <DragDropContext onDragEnd={onDragEnd}>
                                <Droppable
                                    droppableId='droppable'
                                    direction='vertical'
                                >
                                    {(provided) => (
                                        <div
                                            ref={provided.innerRef}
                                            {...provided.droppableProps}
                                        >
                                            {translateServiceInstanceList !== null &&
                                                serviceInstanceConfigMap !== null &&
                                                translateServiceInstanceList.map((serviceInstanceKey, index) => {
                                                    const config = serviceInstanceConfigMap[serviceInstanceKey] ?? {};
                                                    const enable = config['enable'] ?? true;

                                                    return (
                                                        <Draggable
                                                            key={serviceInstanceKey}
                                                            draggableId={serviceInstanceKey}
                                                            index={index}
                                                        >
                                                            {(provided) => (
                                                                <div
                                                                    ref={provided.innerRef}
                                                                    {...provided.draggableProps}
                                                                >
                                                                    {enable ? (
                                                                    <TargetArea
                                                                        {...provided.dragHandleProps}
                                                                        onToggle={toggleService}
                                                                        index={index}
                                                                        name={serviceInstanceKey}
                                                                        translateServiceInstanceList={
                                                                            translateServiceInstanceList
                                                                        }
                                                                        pluginList={pluginList}
                                                                        serviceInstanceConfigMap={
                                                                            serviceInstanceConfigMap
                                                                        }
                                                                    />
                                                                    ) : (
                                                                        <DisabledServiceRow
                                                                            {...provided.dragHandleProps}
                                                                            name={serviceInstanceKey}
                                                                            pluginList={pluginList}
                                                                            serviceInstanceConfigMap={serviceInstanceConfigMap}
                                                                            onToggle={toggleService}
                                                                        />
                                                                    )}
                                                                    <Spacer y={2} />
                                                                </div>
                                                            )}
                                                        </Draggable>
                                                    );
                                                })}
                                        </div>
                                    )}
                                </Droppable>
                            </DragDropContext>
                        </div>
                    </div>
                </div>
            </div>
        )
    );
}
