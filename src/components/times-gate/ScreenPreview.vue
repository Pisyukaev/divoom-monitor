<script setup lang="ts">
import { ref, computed, watch, onMounted, onUnmounted } from 'vue';
import type { CSSProperties } from 'vue';
import { useI18n } from 'vue-i18n';
import { Close, WarningFilled } from '@element-plus/icons-vue';
import type { ScreenConfig, TextElement } from '../../types/screen';
import { SCREEN_SIZE, renderScreen, textBounds, textExtent } from '../../utils/screenRender';

const props = defineProps<{
  config: ScreenConfig;
  scale?: number;
  selectedText?: TextElement | null;
  /** Read-only thumbnail: no grid, no text handles, no frame. */
  compact?: boolean;
  /**
   * What the device shows now (e.g. a dial from the Divoom app), drawn dimmed
   * while this screen has nothing of its own; sending the screen replaces it.
   */
  devicePicture?: string | null;
}>();

const emit = defineEmits<{
  'update:text-position': [textId: number, x: number, y: number];
  'text-click': [textId: number | null];
  'text-delete': [textId: number];
}>();

const { t } = useI18n();

const previewSize = computed(() => props.scale || 400);
const scaleFactor = computed(() => previewSize.value / SCREEN_SIZE);

// The preview shows the exact picture that is sent to the device
// (utils/screenRender.ts); text handles are drawn on top of it.
const rendered = ref<string | null>(null);
const imageError = ref<string | null>(null);
const isEmpty = computed(() => !props.config.image && props.config.texts.length === 0);

let renderSeq = 0;
let renderTimer: ReturnType<typeof setTimeout> | undefined;

async function render() {
  const seq = ++renderSeq;
  if (isEmpty.value) {
    rendered.value = null;
    imageError.value = null;
    return;
  }
  try {
    const result = await renderScreen(props.config);
    if (seq !== renderSeq) return; // a newer render started meanwhile
    rendered.value = result.dataUrl;
    imageError.value = result.imageError;
  } catch (e) {
    if (seq === renderSeq) imageError.value = String(e);
  }
}

watch(
  () => [props.config.image, props.config.texts],
  () => {
    clearTimeout(renderTimer);
    renderTimer = setTimeout(render, 16); // coalesce drag updates into one frame
  },
  { deep: true, immediate: true },
);

const previewRef = ref<HTMLDivElement | null>(null);
const draggedTextId = ref<number | null>(null);
const dragOffset = ref({ x: 0, y: 0 });
const isDragging = ref(false);
const mouseDownPosition = ref({ x: 0, y: 0 });
/** Snap guides shown while dragging: the screen's vertical / horizontal center line. */
const guides = ref({ vertical: false, horizontal: false });

/** Screen pixels within which a dragged text snaps to the screen's center (Alt: no snapping). */
const SNAP = 3;
const CENTER = SCREEN_SIZE / 2;

function handleTextMouseDown(e: MouseEvent, text: TextElement) {
  if (!previewRef.value || e.button !== 0) return;
  // Select at once, so a text can be grabbed and dragged in one move.
  if (props.selectedText?.id !== text.id) emit('text-click', text.id);

  mouseDownPosition.value = { x: e.clientX, y: e.clientY };
  isDragging.value = false;

  const rect = previewRef.value.getBoundingClientRect();
  dragOffset.value = {
    x: e.clientX - rect.left - text.x * scaleFactor.value,
    y: e.clientY - rect.top - text.y * scaleFactor.value,
  };
  draggedTextId.value = text.id;
}

function handleMouseMove(e: MouseEvent) {
  if (draggedTextId.value === null || !previewRef.value) return;

  // More than 5px of movement counts as a drag rather than a click.
  if (Math.abs(e.clientX - mouseDownPosition.value.x) > 5 || Math.abs(e.clientY - mouseDownPosition.value.y) > 5) {
    isDragging.value = true;
  }
  if (!isDragging.value) return;

  const rect = previewRef.value.getBoundingClientRect();
  const clamp = (v: number) => Math.max(0, Math.min(SCREEN_SIZE - 1, v));
  let x = clamp((e.clientX - rect.left - dragOffset.value.x) / scaleFactor.value);
  let y = clamp((e.clientY - rect.top - dragOffset.value.y) / scaleFactor.value);

  const text = props.config.texts.find((t) => t.id === draggedTextId.value);
  let vertical = false;
  let horizontal = false;
  if (text && !e.altKey) {
    const box = textExtent({ ...text, x, y });
    const dx = CENTER - (box.x + box.width / 2);
    const dy = CENTER - (box.y + box.height / 2);
    if (Math.abs(dx) <= SNAP) { x += dx; vertical = true; }
    if (Math.abs(dy) <= SNAP) { y += dy; horizontal = true; }
  }
  guides.value = { vertical, horizontal };
  emit('update:text-position', draggedTextId.value, x, y);
}

function handleMouseUp() {
  guides.value = { vertical: false, horizontal: false };
  draggedTextId.value = null;
  isDragging.value = false;
}

function boxStyle(x: number, y: number, width: number, height: number): CSSProperties {
  const s = scaleFactor.value;
  return { left: `${x * s}px`, top: `${y * s}px`, width: `${width * s}px`, height: `${height * s}px` };
}

/** A text's box on the preview: the drawn text plus a pixel around it, never past the screen. */
function handleBox(text: TextElement) {
  const b = textBounds(text);
  const x0 = Math.max(b.x - 1, 0);
  const y0 = Math.max(b.y - 1, 0);
  const x1 = Math.min(b.x + b.width + 1, SCREEN_SIZE);
  const y1 = Math.min(b.y + b.height + 1, SCREEN_SIZE);
  return { x: x0, y: y0, width: x1 - x0, height: y1 - y0 };
}

function getTextHandleStyle(text: TextElement): CSSProperties {
  const b = handleBox(text);
  return boxStyle(b.x, b.y, b.width, b.height);
}

const DELETE_SIZE = 18;

/** The delete button sits on the selected text's top-right corner, inside the preview. */
const deleteButtonStyle = computed<CSSProperties | null>(() => {
  const text = props.selectedText;
  if (!text || isDragging.value) return null;
  const b = handleBox(text);
  const s = scaleFactor.value;
  const max = previewSize.value - DELETE_SIZE - 2;
  const clamp = (v: number) => Math.max(2, Math.min(max, v));
  return {
    left: `${clamp((b.x + b.width) * s - DELETE_SIZE / 2)}px`,
    top: `${clamp(b.y * s - DELETE_SIZE / 2)}px`,
    width: `${DELETE_SIZE}px`,
    height: `${DELETE_SIZE}px`,
  };
});

onMounted(() => {
  window.addEventListener('mousemove', handleMouseMove);
  window.addEventListener('mouseup', handleMouseUp);
});

onUnmounted(() => {
  clearTimeout(renderTimer);
  window.removeEventListener('mousemove', handleMouseMove);
  window.removeEventListener('mouseup', handleMouseUp);
});
</script>

<template>
  <div ref="previewRef" class="screen-preview" :class="{ compact }" :style="{
    width: `${previewSize}px`,
    height: `${previewSize}px`,
  }">
    <div class="preview-background" @click="emit('text-click', null)">
      <img v-if="rendered" :src="rendered" alt="Screen preview" class="preview-image" draggable="false" />
      <img v-else-if="devicePicture" :src="devicePicture" alt="" class="preview-image device-picture"
        draggable="false" />
      <div v-else class="empty-background">
        <span v-if="!compact">128 × 128</span>
      </div>
      <div v-if="!compact" class="grid-overlay"></div>
    </div>

    <div v-if="imageError && !compact" class="image-error">
      <el-icon><WarningFilled /></el-icon>
      <span>{{ t('screenEditor.imageLoadError', { error: imageError }) }}</span>
    </div>

    <template v-if="!compact">
      <div v-if="guides.vertical" class="guide guide-vertical" />
      <div v-if="guides.horizontal" class="guide guide-horizontal" />
      <div v-for="text in config.texts" :key="text.id" class="text-handle"
        :class="{ 'text-handle-selected': props.selectedText?.id === text.id, 'is-dragging': draggedTextId === text.id && isDragging }"
        :style="getTextHandleStyle(text)" @mousedown.prevent="handleTextMouseDown($event, text)" />
      <button v-if="deleteButtonStyle && selectedText" class="delete-button" :style="deleteButtonStyle"
        :title="t('textElement.delete')" :aria-label="t('textElement.delete')" @mousedown.stop.prevent
        @click.stop="emit('text-delete', selectedText.id)">
        <el-icon><Close /></el-icon>
      </button>
    </template>
  </div>
</template>

<style scoped>
.screen-preview {
  position: relative;
  border-radius: 14px;
  background-color: #000;
  overflow: hidden;
  user-select: none;
  box-shadow: 0 0 0 6px var(--app-screen-bezel), 0 12px 32px rgba(0, 0, 0, 0.25);
}

.screen-preview.compact {
  border-radius: 10px;
  box-shadow: inset 0 0 0 1px rgba(255, 255, 255, 0.08);
}

.preview-background {
  position: absolute;
  width: 100%;
  height: 100%;
  background-color: #111216;
  background-image: radial-gradient(rgba(255, 255, 255, 0.07) 1px, transparent 1.3px);
  background-size: 8px 8px;
  display: flex;
  align-items: center;
  justify-content: center;
}

.grid-overlay {
  position: absolute;
  inset: 0;
  background-image: linear-gradient(rgba(255, 255, 255, 0.1) 1px, transparent 1px),
    linear-gradient(90deg, rgba(255, 255, 255, 0.1) 1px, transparent 1px);
  background-size: 32px 32px;
  pointer-events: none;
  opacity: 0.3;
}

.preview-image {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  /* Show the 128 × 128 picture as the LCD will: sharp pixels, no blur. */
  image-rendering: pixelated;
}

.device-picture {
  opacity: 0.45;
}

.compact .device-picture {
  opacity: 0.6;
}

.empty-background {
  color: rgba(255, 255, 255, 0.5);
  font-size: 14px;
  position: relative;
}

.image-error {
  position: absolute;
  left: 8px;
  right: 8px;
  bottom: 8px;
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 6px 8px;
  border-radius: 6px;
  background: rgba(0, 0, 0, 0.75);
  color: var(--el-color-danger);
  font-size: 12px;
  z-index: 20;
}

/* Outlines are drawn inside the boxes (negative offset), so nothing reaches past the screen. */
.text-handle {
  position: absolute;
  z-index: 10;
  cursor: move;
}

.text-handle:hover {
  outline: 1px solid rgba(255, 255, 255, 0.45);
  outline-offset: -1px;
}

/* Like a selection in an image editor: a dashed line that shows on light and dark pictures. */
.text-handle-selected,
.text-handle-selected:hover {
  outline: 1px dashed #fff;
  outline-offset: -1px;
  box-shadow: inset 0 0 0 1px rgba(0, 0, 0, 0.7);
}

.guide {
  position: absolute;
  z-index: 9;
  pointer-events: none;
  background: #ff3dbb;
}

.guide-vertical {
  top: 0;
  bottom: 0;
  left: calc(50% - 0.5px);
  width: 1px;
}

.guide-horizontal {
  left: 0;
  right: 0;
  top: calc(50% - 0.5px);
  height: 1px;
}

.delete-button {
  position: absolute;
  z-index: 20;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 0;
  border: none;
  border-radius: 50%;
  background: #f56c6c;
  color: #fff;
  font-size: 11px;
  cursor: pointer;
  box-shadow: 0 1px 4px rgba(0, 0, 0, 0.5);
  transition: transform 0.1s, background-color 0.1s;
}

.delete-button:hover {
  background: #e04848;
  transform: scale(1.12);
}
</style>
