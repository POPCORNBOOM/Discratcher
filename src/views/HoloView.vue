<template>
  <div
    class="page holo"
    @dragover.prevent="onDragOver"
    @dragleave="onDragLeave"
    @drop.prevent="onDrop"
  >
    <Transition name="page"><HoloStart v-if="home" :inert="opening" @create="wizardOpen = true" @browse="openDesign" @open="openDesignAt" /></Transition>
    <Transition name="fade">
    <aside v-show="!home" class="side" :inert="opening">
      <div class="flow fields">
        <HoloTitle ref="title" :name="designName" :folder="designDir" :dirty="dirty" :scene="scene" @name="renameDesign" @describe="setDescription" @size="setDiscSize" />

        <div v-if="missingFiles.length" class="notice warn">
          <UiIcon :path="mdiAlertOutline" />
          <div class="grow">{{ t('holo.missingFiles', { files: missingFiles.join(', ') }) }}</div>
          <UiButton icon-only variant="ghost" :icon="mdiClose" :aria-label="t('common.cancel')" @click="missingFiles = []" />
        </div>

        <div v-if="loadError" class="notice error">
          <UiIcon :path="mdiAlertOctagonOutline" />
          <UiMessage class="grow" :text="loadError" />
          <UiButton icon-only variant="ghost" :icon="mdiClose" :aria-label="t('common.cancel')" @click="loadError = ''" />
        </div>

        <UiAccordion v-model="openGroup">
          <!-- Where on the disc this position is, how it is solved, its crops and what it shows. -->
          <UiSection name="positions" :icon="mdiCrosshairsGps" :title="t('holo.positions')">
            <HoloPositions :positions="scene.positions" :shown="position" :picked="selected.groups" :max="MAX_POSITIONS" :history="dragHistory" @pick="(id, e) => pick({ kind: 'group', id }, e)" @add="addPosition" @duplicate="duplicatePosition" @remove="removePosition" @spin="setPositionSpin" @turn="setPhi" @tilt="position.tiltDeg = $event" @edit="beginControlEdit" @place="placePositions" />

            <UiAccordion v-model="positionPart">
              <HoloCrops :crops="position.crops" :picked="selected.cropId" :thumbnails="smallPictures" :history="dragHistory" @pick="selectCrop" @add="addCropKind" @toggle="toggleCropVisibility" @duplicate="duplicateCrop" @delete="removeCrop" @place="placeCrops" />

              <HoloContents v-model:expanded="expandedId" :group="position" :picked="selected.items" :frame="selectedFrame" :thumbnails="smallPictures" :loading="loadingMesh" :history="dragHistory" @pick="(id, e) => pick({ kind: 'item', id }, e)" @frame="pickFrame" @add="ADD[$event]()" @add-frames="addFrames" @remove-frame="removeFrame" @toggle="toggleVisibility" @duplicate="duplicateItems" @delete="deleteItems" @place="placeItems" />

              <!-- This group's own lamp, in place of the global one. -->
              <UiSection name="light" :icon="mdiSpotlightBeam" :title="t('holo.lightSource')">
                <UiSegmented :model-value="light.own.value ? 'own' : 'global'" :options="lightScopes" :aria-label="t('holo.lightSource')" @update:model-value="light.setOwn($event === 'own')" />
              </UiSection>
            </UiAccordion>
          </UiSection>

          <HoloDataSettings :scene="scene" :ring="ring" @edit="beginControlEdit" />

          <!-- The lamp and where you look from, for every position without its own. -->
          <UiSection name="lighting" :icon="mdiLightbulbOutline" :title="t('holo.lighting')">
            <p v-if="followingLight < scene.positions.length" class="small muted">{{ t('holo.lightFollowing', { n: followingLight, of: scene.positions.length }) }}</p>
            <HoloLightSettings :light="light.global" @edit="beginControlEdit" />
            <UiSwitch v-model="showEye">{{ t('holo.showEye') }}</UiSwitch>
          </UiSection>
        </UiAccordion>
      </div>

      <HoloBurn :ready="canBurn" :reason="burnReason" @burn="burnDesign" @export="exportDesignIso" />
    </aside>
    </Transition>

    <!-- Centre stage: Edit | Preview -->
    <Transition name="fade">
    <div v-show="!home" class="stage" :inert="opening" :style="{ '--bar': `${barHeight}px` }">
      <HoloStageBar v-model:tab="tab" v-model:mode="gizmoMode" v-model:snap="snap" v-model:isolate="isolate" class="over" :shown="shownTab" :can-undo="!!undoStack.length" :can-redo="!!redoStack.length" :can-render="hasPreviewSource" :can-focus="!!handleId" :has-selection="hasSelection" :readout="previewReadout" @do="STAGE_ACTIONS[$event]()" @height="barHeight = $event">
        <template v-if="isDev">
          <UiButton icon-only variant="ghost" :icon="mdiImageOutline" aria-label="Thumbnail (dev)" @click="devThumb" />
        </template>
      </HoloStageBar>

      <!-- The settings of what is picked, or of the group's own light, beside the disc in edit and preview alike. -->
      <Transition name="fade">
      <HoloSettingsPanel v-if="panelName !== null" :name="panelName" :resets="!ownLightOpen && (!!selectedCrop || !!selectedModel)" @reset="selectedCrop ? cropSettings?.reset() : resetModel()" @close="closePanel">
        <HoloLightSettings v-if="ownLightOpen" :light="light.group" @edit="beginControlEdit" />
        <HoloCropSettings v-else-if="selectedCrop" ref="cropSettings" :crop="selectedCrop" @step="pushHistory" @edit="beginControlEdit" @changed="syncPickedCrops" @replace="replaceSelectedMaskImage" />
        <HoloModelSettings v-else-if="selectedModel" v-model:exact="modelExact" v-model:matrix-open="matrixOpen" :models="pickedModels" :neutral="position.neutral ?? 0" :copying="copying" @step="pushHistory" @edit="beginControlEdit" @neutral="setNeutral" @copy-frames="copyAsFrames(selectedModel.id)" />
        <HoloTextSettings v-else-if="selectedImage?.text" :image="selectedImage" :text="selectedImage.text" :outer-mm="radii.outer" :mid-mm="midMm" @step="pushHistory" @edit="beginControlEdit" @draw="changeText" @colour="setPicturesColour" @exposure="setPicturesExposure" />
        <HoloPictureSettings
          v-else-if="selectedImage && editLayer"
          :images="pickedPictures"
          :layer="editLayer"
          :frame="selectedFrame"
          :spin="!!position.spin"
          :dark="!!pictures[editLayer.path]?.suggestInvert"
          :relief="reliefOf(selectedImage)"
          :relief-busy="reliefBusy"
          :across-mm="2 * radii.outer"
          @edit="beginControlEdit"
          @colour="setPicturesColour"
          @exposure="setPicturesExposure"
          @invert="invertPicture"
          @reset="resetPicture"
          @raise="giveDepth(selectedImage.id)"
          @relief="setRelief(selectedImage.id, $event)"
          @depth="setDepth(selectedImage.id, $event)"
          @flatten="flatten(selectedImage.id)"
          @clip="repickClip(selectedImage)"
          @copy-frames="copyAsFrames(selectedImage.id)"
        >
          <UiAdvanced v-if="selectedImage.colour && media === 'dvd'" :label="t('holo.deadZoneCarriers')">
            <UiSwitch :model-value="!!scene.deadZoneCarriers" @update:model-value="setDeadZoneCarriers">{{ t('holo.deadZoneCarriersOn') }}</UiSwitch>
            <p class="small muted">{{ t('holo.deadZoneCarriersHint') }}</p>
          </UiAdvanced>
          <UiAdvanced v-if="media === 'dvd' && !selectedImage.colour && !isAnimation(selectedImage) && !reliefOf(selectedImage)" :label="t('holo.dvdTone')">
            <UiSelect :label="t('holo.dvdTone')" :model-value="selectedImage.dvdTone ?? 'original'" :options="toneOptions" @update:model-value="setDvdTone" />
            <p v-if="selectedImage.dvdTone && selectedImage.dvdTone !== 'original'" class="small muted">{{ t('holo.dvdToneHint') }}</p>
          </UiAdvanced>
        </HoloPictureSettings>
      </HoloSettingsPanel>
      </Transition>

      <!-- Edit viewport -->
      <Transition name="stage">
      <div v-show="shownTab === 'edit'" class="stage-body" data-tutorial="holo.viewport">
        <HoloViewport3D
          ref="viewportRef"
          :objects="drawnModels"
          :positions="scene.positions"
          :position-id="position.id"
          :meshes="meshCache"
          :selected-id="rendering ? null : handleId"
          :group-ids="selected.items"
          :mode="gizmoMode"
          :snap="snap"
          :inner-radius-mm="radii.inner"
          :data-outer-mm="ring.dataSummary.value?.outerMm"
          :outer-radius-mm="radii.outer"
          :lamp-mm="editedLight.light.value.lampMm"
          :show-light="lightOpen || selected.lamp"
          :show-eye="showEye"
          :distance-mm="editedLight.light.value.distanceMm"
          :images="drawnPictures"
          :thumbnails="thumbnails"
          :depths="reliefDepths"
          :selected-image-id="rendering ? null : selectedImage?.id ?? null"
          :selected-crop-id="rendering ? null : selected.cropId"
          :isolate="isolate && !rendering"
          :zones="zones"
          :colour-reach="colourReach"
          @pick="pickOnDisc"
          @image-transform="onImageTransform"
          @crop-transform="onCropTransform"
          @position="pick({ kind: 'group', id: $event })"
          @transform-start="pushHistory"
          @transform-change="onTransformChange"
        />
        <div v-if="dropHover" class="drop-scrim">
          <UiIcon :path="mdiFilePlusOutline" :size="28" />
          <span>{{ t('holo.dropHint') }}</span>
        </div>
        <div v-if="!hasItems && !loadingMesh && !opening && !dropHover" class="hint">{{ t('holo.dropHint') }}</div>
        <div class="float left small muted gestures edit-gestures">
          <span v-for="g in EDIT_GESTURES" :key="g.text" class="gesture"><UiIcon :path="g.icon" :size="16" />{{ t(g.text) }}</span>
        </div>
        <HoloLegend v-if="zones !== 'crop' || isCropped" class="float" :zones="zones" />
      </div>
      </Transition>

      <!-- Preview: drag round the disc to turn it, move across it to tilt it -->
      <Transition name="stage">
      <div v-show="shownTab === 'preview'" class="stage-body" data-tutorial="holo.preview">
        <HoloPreview v-if="previewVisited" v-model:turn="lookTurn" v-model:preview-t="previewT" :active="tab === 'preview' && hasPreviewSource" :weights="weights" :tables="tables" :inner-radius-mm="radii.inner" :outer-radius-mm="radii.outer" :lamp-mm="light.group.light.value.lampMm" :distance-mm="light.group.light.value.distanceMm" :tilt-deg="sweep" />
        <div v-if="!hasPreviewSource && !opening" class="hint">{{ t('holo.previewEmpty') }}</div>
        <div v-if="previewBusy" class="float small muted">{{ solvingText }}</div>
        <div v-if="hasPreviewSource" class="float left small muted gestures">
          <span v-for="g in PREVIEW_GESTURES" :key="g.text" class="gesture"><UiIcon :path="g.icon" :size="16" />{{ t(g.text) }}</span>
        </div>
      </div>
      </Transition>
    </div>
    </Transition>
    <Transition name="waiting">
      <div v-if="(opening && !wizardOpen) || loadingMesh" class="waiting" :class="{ through: !opening }">
        <UiLoading :label="t(opening ? 'holo.opening' : 'holo.loadingModel')" :progress="loading" />
      </div>
    </Transition>

    <AddImagesDialog v-if="imagesAsk" :count="imagesAsk.count" @close="imagesAsk.answer(null)" @pick="imagesAsk.answer" />
    <AddVideoDialog v-if="videoAsk" :key="videoAsk.path" :path="videoAsk.path" :was="videoAsk.was" :take="takeVideo" @close="videoAsk = null" @other="otherVideo" />
    <DepthModelDialog v-if="depthFor" @close="depthFor = ''" @install="installForDepth" />
    <RenderDialog v-if="renderOpen" :preview="renderPreview" :tilt-deg="sweep ?? DEFAULT_SWEEP_DEG" :busy="renderBusy" :waiting="solvingText" @close="renderOpen = false" @save="saveRender" />
    <NewDesignDialog v-if="wizardOpen" :create="startDesign" :loading="loading" :pick="wizardPick" @close="wizardOpen = false; wizardPick = undefined" />
    <UiDialog v-if="templateOverwrite" :title="t('holo.templateOverwriteTitle')" @close="templateOverwrite = ''">
      <p>{{ t('holo.templateOverwriteBody', { name: templateOverwrite }) }}</p>
      <template #actions>
        <UiButton variant="ghost" @click="templateOverwrite = ''">{{ t('common.cancel') }}</UiButton>
        <UiButton variant="danger" @click="saveAsTemplate(true)">{{ t('holo.overwrite') }}</UiButton>
      </template>
    </UiDialog>
    <UiDialog v-if="pendingDiscard" :title="t('holo.discardTitle')" @close="pendingDiscard = null">
      <p>{{ t('holo.discardBody') }}</p>
      <template #actions>
        <UiButton variant="ghost" @click="pendingDiscard = null">{{ t('common.cancel') }}</UiButton>
        <UiButton variant="danger" @click="discardAndGo">{{ t('holo.discard') }}</UiButton>
        <UiButton variant="solid" @click="saveAndGo">{{ t('holo.saveDesign') }}</UiButton>
      </template>
    </UiDialog>
    <SaveDesignDialog
      v-if="saveDialog"
      :as-new="saveDialog.asNew"
      :initial-name="designName"
      :initial-location="saveDialog.location"
      :save="commitSaveDesign"
      @close="closeSaveDialog"
    />
  </div>
</template>

<script setup lang="ts">
import { composeThumb, THUMB_DISC } from '../holo/designThumb'
import { thanksScene } from '../holo/thanksDisc'
import { mdiAlertOctagonOutline, mdiAlertOutline, mdiClose, mdiCrosshairsGps, mdiCursorDefaultOutline, mdiFilePlusOutline, mdiImageOutline, mdiLightbulbOutline, mdiMouse, mdiMouseLeftClickOutline, mdiMouseRightClickOutline, mdiMouseScrollWheel, mdiSpotlightBeam } from '@mdi/js'
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowReactive, shallowRef, watch } from 'vue'
import { call, on, defaultDesignLocation, pickDesign, pickImage, pickImages, pickModel, pickPngSave, pickFolder, pickSavePath, pickVideo, CANCELLED, revealPath, openInBrowser } from '../api'
import type { LocalTemplate } from '../holo/templates'
import { colourReachOf, type ZoneKind } from '../holo/usability'
import AddImagesDialog, { type ImagesAs } from '../components/AddImagesDialog.vue'
import AddVideoDialog from '../components/AddVideoDialog.vue'
import DepthModelDialog from '../components/DepthModelDialog.vue'
import RenderDialog, { type RenderChoice } from '../components/RenderDialog.vue'
import HoloBurn from '../components/HoloBurn.vue'
import HoloContents, { type AddKind } from '../components/HoloContents.vue'
import HoloCrops from '../components/HoloCrops.vue'
import HoloCropSettings from '../components/HoloCropSettings.vue'
import HoloDataSettings from '../components/HoloDataSettings.vue'
import HoloLegend from '../components/HoloLegend.vue'
import HoloLightSettings from '../components/HoloLightSettings.vue'
import HoloSettingsPanel from '../components/HoloSettingsPanel.vue'
import HoloModelSettings from '../components/HoloModelSettings.vue'
import UiSelect from '../components/UiSelect.vue'
import { dvdTones } from '../types'
import HoloPictureSettings from '../components/HoloPictureSettings.vue'
import HoloPositions from '../components/HoloPositions.vue'
import HoloPreview from '../components/HoloPreview.vue'
import HoloStageBar, { GIZMOS, type StageAction } from '../components/HoloStageBar.vue'
import HoloStart from '../components/HoloStart.vue'
import HoloTextSettings from '../components/HoloTextSettings.vue'
import HoloTitle from '../components/HoloTitle.vue'
import HoloViewport3D, { type DiscThing, type GizmoMode } from '../components/HoloViewport3D.vue'
import UiAccordion from '../components/UiAccordion.vue'
import UiAdvanced from '../components/UiAdvanced.vue'
import UiButton from '../components/UiButton.vue'
import UiIcon from '../components/UiIcon.vue'
import UiMessage from '../components/UiMessage.vue'
import UiSection from '../components/UiSection.vue'
import UiSegmented from '../components/UiSegmented.vue'
import UiSwitch from '../components/UiSwitch.vue'
import {
  DEFAULT_DISTANCE_MM,
  DEFAULT_PICTURE_EXPOSURE,
  LAMP_HELD_MM,
  LAMP_ID,
  DEFAULT_SWEEP_DEG,
  tiltAt,
  physicalOuterOfSize,
  portraitHalfMm,
  type DiscSizeCm,
  type Vec3,
} from '../holo/constants'
import { defaultModelMotion } from '../holo/motion'
import { decodeDisplayMesh, type DisplayMeshData } from '../holo/sampleMesh'
import {
  cloneCrop,
  cloneScene,
  defaultInkStyle,
  defaultObjectPlacement,
  discRadiiMm,
  emptyScene,
  fileBaseName,
  filesIn,
  freePhi,
  makeCircleCrop,
  makeCropId,
  makeMaskCrop,
  makeObjectId,
  makePolygonCrop,
  makePosition,
  makeSectorCrop,
  wrapDeg,
  round1,
  sceneDiscSize,
  validateScene,
  type CropKind,
  type HoloCrop,
  type HoloImage,
  type HoloItem,
  type HoloPosition,
  allModels,
  allPictures,
  isModel,
  isPicture,
  itemUnderNewIds,
  placedModels,
  placedPictures,
  positionOf,
  removeItem,
  type HoloScene,
  type HoloSceneObject,
  type VideoMade,
  lightOf,
} from '../holo/scene'
import { hasActiveCrop } from '../holo/cropGlsl'
import { pickReason } from '../calibrationOptions'
import { issueOf, mediaOf, sizeCm } from '../catalog'
import { t } from '../i18n'
import { worded } from '../messages'
import { notifyError, notifySuccess, notifyWarning } from '../notices'
import { useProcess, type BurnPlan, type DiscPicture, type StepContext, type ViewingSetup } from '../stores/process'
import { COMPOSE_SECONDS } from '../etaModel'
import { useStudio } from '../stores/studio'
import { completeTutorialStep, tutorialSession } from '../tutorial/tutorials'
import type { ArtworkAnalysis, ImageFor, Layer } from '../types'
import { fileName, makeLayer, nudge, resetPlacement } from '../layers'
import { placedGroup } from '../holo/listDrag'
import { frameAt, frameRows, frameTime, framesOf, isAnimation, MAX_ANIMATION_FRAMES, setFrames, tiltOf, wholeOf } from '../holo/animation'
import { drawDiscText, layText, newText, textPlace, type DiscText } from '../holo/discText'
import { createAiTools, saveShots, type AiDesigner } from '../holo/aiTools'
import { createDiscTools } from '../holo/discTools'
import { DEFAULT_RELIEF, placeRelief, readDepth, reliefIn, reliefLayer, useRelief, type DepthMap, type ReliefLook } from '../holo/relief'
import { tiltsAcross, useRenders, type RenderLook } from '../holo/renders'
import type { SimulatedLook } from '../holo/simulatedDisc'
import { takeFrames, VIDEO_EXT_RE, type OpenVideo, type VideoClip } from '../holo/video'
import { depthModel, installDepthModel, readDepthModel } from '../depthModel'
import { designerTools } from '../mcp'
import { cropLabel } from '../holo/cropWords'
import { useDataRing } from '../holo/dataRing'
import { designNameError } from '../holo/designFolder'
import { useSceneHistory } from '../holo/history'
import { loadRecents } from '../holo/recents'
import { previewPreset } from '../holo/referenceDiscs'
import { useSceneLight } from '../holo/sceneLight'
import { useSelection, type Target } from '../holo/selection'
import { submissionUrl } from '../holo/community'
import NewDesignDialog, { type DesignStart, type DesignTarget } from '../components/NewDesignDialog.vue'
import SaveDesignDialog from '../components/SaveDesignDialog.vue'
import UiDialog from '../components/UiDialog.vue'
import UiLoading, { type Loading } from '../components/UiLoading.vue'

const s = useStudio()
const p = useProcess()

// ---- Scene & editor state ----
const tab = ref<'edit' | 'preview'>('edit')
/**
 * The view on screen, a step behind `tab`: on the way to the preview the edit view first swings
 * straight down onto the disc, turned as the preview shows it, and only then hands over; on the
 * way back it takes over face-on and swings back to where it was.
 */
const shownTab = ref<'edit' | 'preview'>('edit')
/** How long the edit view takes to swing face-on and back, ms. */
const SWING_MS = 420
const gizmoMode = ref<GizmoMode>('all')
const snap = ref(false)
/** The 3D view shows only the selected model or picture. */
const isolate = ref(false)
const scene = ref<HoloScene>(emptyScene())
const { undoStack, redoStack, pushHistory, beginControlEdit, dragHistory, clearHistory, stepBack, stepForward } = useSceneHistory(scene)
const { selected, position, pickedPositions, pickedItems, selectedCrop, selectedModel, selectedImage, handleId, click, selectGroup, selectItems, selectCrop, selectFrame, selectLamp, leaveCrop, showGroup, heir, begin } = useSelection(scene)
/** Whether the edit view draws the eye colour pictures are solved for: a view setting, not saved. */
const showEye = ref(false)
/** The settings group open in the side panel. */
const openGroup = ref('positions')
/** Which part of the position group is open: its crops, its contents or its light. */
const positionPart = ref('contents')
function openPositionPart(part: 'crops' | 'contents' | 'light') {
  openGroup.value = 'positions'
  positionPart.value = part
}
// What is picked, in a list or on the disc, has its settings open.
watch([() => selected.value.kind, () => selected.value.items[0], () => selected.value.cropId, () => selected.value.lamp], ([kind, , , lamp]) => {
  if (lamp) {
    if (openGroup.value === 'lighting') return
    if (light.own.value) openPositionPart('light')
    else openGroup.value = 'lighting'
  } else if (kind !== 'group') openPositionPart(kind === 'crop' ? 'crops' : 'contents')
})
const MAX_POSITIONS = 24
/** Every model and every picture in the design, whichever position holds it. */
const sceneModels = computed(() => allModels(scene.value))
const scenePictures = computed(() => allPictures(scene.value))
const visiblePictures = computed(() => scenePictures.value.filter((i) => i.visible))
const hasItems = computed(() => scene.value.positions.some((q) => q.items.length > 0))
/** What the viewport draws, each with the position holding it. */
const drawnModels = computed(() => placedModels(scene.value))
const drawnPictures = computed(() => {
  const spinning = new Set(scene.value.positions.filter((q) => q.spin).map((q) => q.id))
  // An animation shows the frame the preview is tilted to, placed and toned as that frame is; a relief stands there raised, as a model does.
  return placedPictures(scene.value).filter((i) => i.visible).map((i) => (isAnimation(i) && !spinning.has(i.positionId) ? { ...i, ...frameDrawn(i), id: i.id, raised: raisedBy(i) } : i))
})
const positionModels = computed(() => position.value.items.filter(isModel))
/** How far the preview is turned from where its group faces; another group starts from its own. */
const turnedBy = ref(0)
watch(() => position.value.id, () => (turnedBy.value = 0))
/** The angle at the top in the preview. */
const lookTurn = computed({ get: () => position.value.phiDeg + turnedBy.value, set: (deg) => (turnedBy.value = deg - position.value.phiDeg) })
/** What the preview draws: the solved disc, and what each sequence looks like. */
const weights = shallowRef<ArrayBuffer | null>(null)
const tables = shallowRef<ArrayBuffer | null>(null)
let tablesFor = ''
const previewVisited = ref(false)
const missingFiles = ref<string[]>([])
const loadingMesh = ref(false)
/** Kept on the page: the title bar's notice is gone before a slow load is noticed. */
const loadError = ref('')
const dropHover = ref(false)
const viewportRef = ref<InstanceType<typeof HoloViewport3D> | null>(null)

// Cached decoded meshes keyed by model path
const meshCache = shallowReactive(new Map<string, DisplayMeshData>())

// Where in the sweep the preview is held (not saved, not sent to the solver).
const previewT = ref(0.5)
/** The selected model's exact position, turn and size replace its depth and size sliders. */
const modelExact = ref(false)
/** The matrix shown for a preset; a custom one always is. */
const matrixOpen = ref(false)
/** The frame of an animation that is drawn: the one picked in the list, to be placed, else the one the preview is tilted to. */
function frameDrawn(i: HoloImage): Layer {
  if (raisedBy(i)) return reliefLayer(i, reliefIn(i)!)
  const frames = framesOf(i)
  return frames[i.id === selectedImage.value?.id && selectedFrame.value !== null ? selectedFrame.value : frameAt(previewT.value, frames.length)]
}
/** How far the shown position tilts for what moves on it; null when nothing does. */
const sweep = computed(() => tiltOf(position.value))

// ---- Preview state ----
const previewBusy = ref(false)
/** How much of the solve on the way is done, percent. */
const previewPercent = ref(0)
const solvingText = computed(() => (previewBusy.value ? t('holo.previewSolving', { n: previewPercent.value }) : t('holo.previewSolve')))
/** What the mouse does in each view, as an icon and a few words. */
const EDIT_GESTURES = [
  { icon: mdiMouseLeftClickOutline, text: 'holo.gesturePick' },
  { icon: mdiMouse, text: 'holo.gestureOrbit' },
  { icon: mdiMouseRightClickOutline, text: 'holo.gesturePan' },
  { icon: mdiMouseScrollWheel, text: 'holo.gestureZoom' },
]
const PREVIEW_GESTURES = [
  { icon: mdiMouseLeftClickOutline, text: 'holo.gestureDrag' },
  { icon: mdiMouseScrollWheel, text: 'holo.gestureWheel' },
  { icon: mdiCursorDefaultOutline, text: 'holo.gestureTilt' },
]
let previewTimer = 0

// ---- Derived values ----
const designSize = computed<DiscSizeCm>(() => sceneDiscSize(scene.value))
const presetSize = computed<DiscSizeCm | null>(() => (s.preset ? sizeCm(s.preset) : null))
const sizeMismatch = computed(() => presetSize.value != null && presetSize.value !== designSize.value)
const ready = computed(() => !!s.preset && !sizeMismatch.value)
/** The kind of disc the design is shown on: the calibration's. */
const media = computed(() => mediaOf(previewPreset(s.preset, designSize.value)))
const colourReach = computed(() => colourReachOf(media.value, !!scene.value.deadZoneCarriers))
const visibleObjects = computed(() => sceneModels.value.filter((o) => o.visible))
const hasPreviewSource = computed(() => visibleObjects.value.length > 0 || visiblePictures.value.length > 0)
/** The stage bar's, px. */
const barHeight = ref(32)
const canBurn = computed(() => ready.value && hasPreviewSource.value && !s.job)
/** Why a design cannot be burned with the disc picked. */
const burnReason = computed(() => (!s.preset ? pickReason(s) : sizeMismatch.value ? t('holo.sizeMismatch', { design: designSize.value, preset: presetSize.value ?? 12 }) : ''))
const radii = computed(() => discRadiiMm(s.preset, designSize.value))
function setDiscSize(next: DiscSizeCm) {
  if (next === designSize.value) return
  pushHistory()
  scene.value.discSizeCm = next
  sceneChanged()
}

const deg = (x: number) => `${x.toFixed(1)}°`
const degInt = (x: number) => `${Math.round(x)}°`
const previewReadout = computed(() =>
  sweep.value !== null
    ? `${degInt(lookTurn.value)}  ${deg(tiltAt(sweep.value, previewT.value))}`
    : degInt(lookTurn.value),
)

// ---- Data in the inner ring ----
const ring = useDataRing({
  scene,
  preset: () => previewPreset(s.preset, designSize.value),
  pushHistory,
})

// ---- Undo and redo ----
function undo() {
  if (stepBack()) void ensureMeshesLoaded(sceneModels.value)
}
function redo() {
  if (stepForward()) void ensureMeshesLoaded(sceneModels.value)
}

// ---- Selecting: the lists, the settings and the disc all go by `useSelection` ----
function pick(to: Target, e?: MouseEvent | KeyboardEvent) {
  turnedBy.value = 0
  click(to, e)
}
function pickOnDisc(thing: DiscThing | null, e: PointerEvent) {
  // What was being typed is taken before its field goes.
  if (document.activeElement instanceof HTMLElement) document.activeElement.blur()
  if (thing?.kind === 'lamp') selectLamp()
  else if (thing) click(thing, e)
  else selectGroup()
}
const title = ref<InstanceType<typeof HoloTitle> | null>(null)
const cropSettings = ref<InstanceType<typeof HoloCropSettings> | null>(null)
/** The shown group's own light is being set: its settings take the panel. */
const ownLightOpen = computed(() => openGroup.value === 'positions' && positionPart.value === 'light' && light.own.value)
/** What the settings panel is headed with; null when it has nothing to set. */
const panelName = computed(() => {
  if (ownLightOpen.value) return t('holo.lightSource')
  return selectedCrop.value ? cropLabel(selectedCrop.value) : pickedItems.value[0]?.name ?? null
})
function closePanel() {
  if (ownLightOpen.value) positionPart.value = ''
  leaveCrop()
}

const ADD: Record<AddKind, () => Promise<void>> = { picture: addImage, model: addModelFromPicker, video: addVideo, text: addText }
/** A group as it is now, for what was started in it a while ago; the shown one once it is gone. */
const groupNow = (id: string) => scene.value.positions.find((q) => q.id === id) ?? position.value

// ---- Mesh loading & scene mutations ----
async function loadMeshForPath(path: string): Promise<DisplayMeshData> {
  const existing = meshCache.get(path)
  if (existing) return existing
  const buf = await call<ArrayBuffer>('holo_load_mesh', { path })
  const decoded = decodeDisplayMesh(buf)
  meshCache.set(path, decoded)
  return decoded
}

async function ensureMeshesLoaded(objects: HoloSceneObject[], each: () => void = () => {}): Promise<string[]> {
  const missing: string[] = []
  const uniquePaths = Array.from(new Set(objects.map((o) => o.path)))
  await Promise.all(uniquePaths.map((path) => loadMeshForPath(path).then(() => {}, () => void missing.push(path)).then(each)))
  return missing
}

async function addModelPath(path: string, displayName?: string) {
  if (position.value.spin) {
    notifyError(t('holo.spinNoModels'))
    return
  }
  const into = position.value.id
  loadingMesh.value = true
  loadError.value = ''
  try {
    await loadMeshForPath(path)
    pushHistory()
    const q = groupNow(into)
    const place = defaultObjectPlacement(s.preset, q.items.filter(isModel).length, designSize.value)
    const obj: HoloSceneObject = {
      kind: 'model',
      id: makeObjectId(),
      path,
      name: displayName ?? fileBaseName(path),
      visible: true,
      style: defaultInkStyle(),
      motion: defaultModelMotion(),
      ...place,
    }
    q.items.unshift(obj)
    selectItems([obj.id])
    tab.value = 'edit'
  } catch (e) {
    loadError.value = worded(e)
  } finally {
    loadingMesh.value = false
  }
}

async function addModelFromPicker() {
  const path = await pickModel()
  if (!path) return
  await addModelPath(path)
}

/** The selected model and any picked with it: what its settings change. Where they go and how big they are stay each one's own. */
const pickedModels = computed(() => pickedItems.value.filter(isModel))
/** The selected picture and any picked with it. */
const pickedPictures = computed(() => pickedItems.value.filter(isPicture))
/** Several groups picked together: their crops, light and neutral colour change as one. */
const manyPicked = computed(() => pickedPositions.value.length > 1)

function addPosition() {
  if (scene.value.positions.length >= MAX_POSITIONS) return
  pushHistory()
  const q = makePosition(freePhi(scene.value.positions))
  scene.value.positions.push(q)
  selectGroup(q.id)
}

/** A copy of the shown view group, with all it holds, just after it and at the widest free turn. */
function duplicatePosition() {
  if (scene.value.positions.length >= MAX_POSITIONS) return
  const src = position.value
  pushHistory()
  const copy: HoloPosition = JSON.parse(JSON.stringify(src))
  copy.id = makeObjectId()
  if (!copy.spin) copy.phiDeg = freePhi(scene.value.positions)
  copy.crops = copy.crops.map((c) => cloneCrop(c, true))
  copy.items = copy.items.map(itemUnderNewIds)
  scene.value.positions.splice(scene.value.positions.indexOf(src) + 1, 0, copy)
  selectGroup(copy.id)
}

/** Deletes the shown view group with all it shows; a design keeps at least one. */
function removePosition() {
  if (scene.value.positions.length < 2) return
  pushHistory()
  scene.value.positions = scene.value.positions.filter((q) => q !== position.value)
}
function placePositions(ids: string[], id: string, to: number) {
  scene.value.positions = placedGroup(scene.value.positions, ids, id, to)
}
function placeItems(ids: string[], id: string, to: number) {
  position.value.items = placedGroup(position.value.items, ids, id, to)
}

/** A spinning position is solved whatever the turn, so it holds pictures only and stays unturned. */
function setPositionSpin(spin: boolean) {
  const q = position.value
  if (!!q.spin === spin) return
  if (spin && positionModels.value.length) {
    notifyError(t('holo.spinNoModels'))
    return
  }
  pushHistory()
  if (spin) {
    q.spin = true
    q.phiDeg = 0
    turnedBy.value = 0
  } else {
    delete q.spin
  }
}

function setPhi(deg: number) {
  position.value.phiDeg = wrapDeg(deg)
  turnedBy.value = 0
}

// ---- Multi-shape crops ----
/** With several positions picked, their crops are the shown one's: call after any change to these. */
function syncPickedCrops() {
  if (!manyPicked.value) return
  const lead = position.value
  for (const q of pickedPositions.value) {
    if (q.id === lead.id) continue
    const used = new Set<string>()
    q.crops = lead.crops.map((c, idx) => {
      const existingId = q.crops[idx]?.id
      const id = existingId && !used.has(existingId) ? existingId : makeCropId()
      used.add(id)
      return { ...cloneCrop(c), id }
    })
  }
}

function addCrop(crop: HoloCrop) {
  pushHistory()
  position.value.crops.push(crop)
  syncPickedCrops()
  selectCrop(crop.id)
}

function addCropKind(kind: CropKind) {
  if (kind === 'mask') void addMaskCrop()
  else addCrop(kind === 'circle' ? makeCircleCrop() : kind === 'polygon' ? makePolygonCrop() : makeSectorCrop())
}

async function addMaskCrop() {
  const file = await pickImage()
  if (!file) return
  try {
    const [a] = await readPictures([file])
    addCrop(makeMaskCrop(file, a))
  } catch (e) {
    notifyError(e)
  }
}

async function replaceSelectedMaskImage() {
  const c = selectedCrop.value
  if (!c || c.kind !== 'mask') return
  const file = await pickImage()
  if (!file) return
  try {
    const [a] = await readPictures([file])
    pushHistory()
    c.path = file
    c.name = fileBaseName(file)
    c.width = Math.max(1, a.width)
    c.height = Math.max(1, a.height)
    c.channel = a.hasAlpha ? 'alpha' : 'luma'
    syncPickedCrops()
  } catch (e) {
    notifyError(e)
  }
}

function toggleCropVisibility(id: string) {
  const c = position.value.crops.find((x) => x.id === id)
  if (!c) return
  pushHistory()
  c.visible = !c.visible
  syncPickedCrops()
}

function duplicateCrop(id: string) {
  const at = position.value.crops.findIndex((c) => c.id === id)
  if (at < 0) return
  pushHistory()
  const copy = cloneCrop(position.value.crops[at], true)
  if (copy.kind !== 'sector') {
    copy.x = Math.round(Math.min(0.45, copy.x + 0.04) * 1000) / 1000
    copy.y = Math.round(Math.min(0.45, copy.y + 0.04) * 1000) / 1000
  } else {
    copy.offsetDeg = Math.round((((copy.offsetDeg + 15 + 180) % 360) - 180))
  }
  position.value.crops.splice(at + 1, 0, copy)
  syncPickedCrops()
  selectCrop(copy.id)
}

function removeCrop(id: string) {
  const next = selected.value.cropId === id ? heir('crop', [id]) : null
  pushHistory()
  position.value.crops = position.value.crops.filter((c) => c.id !== id)
  syncPickedCrops()
  if (next?.kind === 'crop') selectCrop(next.id)
  else if (next) leaveCrop()
}

/** Crops are worked in list order: a later one has the last word. */
function placeCrops(ids: string[], id: string, to: number) {
  position.value.crops = placedGroup(position.value.crops, ids, id, to)
  syncPickedCrops()
}

function onCropTransform(p: { id: string; x: number; y: number; size: number; stretchX: number; stretchY: number; rotationDeg: number }) {
  const c = position.value.crops.find((x) => x.id === p.id && x.kind !== 'sector')
  if (!c || c.kind === 'sector') return
  Object.assign(c, { x: p.x, y: p.y, size: p.size, stretchX: p.stretchX, stretchY: p.stretchY, rotationDeg: p.rotationDeg })
  syncPickedCrops()
}

// ---- Pictures ----
/** The place among its frames of the one picked; null when the whole animation, or a still picture, is selected. */
const selectedFrame = computed(() => {
  const img = selectedImage.value
  if (!img || !isAnimation(img)) return null
  const k = frameRows(img).findIndex((f) => f.id === selected.value.frameId)
  return k < 0 ? null : k
})
/** What the position holds that has zones of its own; an empty one may come to hold either. */
const zoneKinds = computed<ZoneKind[]>(() => {
  const held = position.value.items
  if (!held.length) return ['depth', 'colour']
  const kinds: ZoneKind[] = []
  if (held.some(isModel)) kinds.push('depth')
  if (held.some((i) => !isModel(i) && i.colour)) kinds.push('colour')
  return kinds
})
/** With no model or picture picked, the zones for models and for colour pictures take turns where both matter. */
const takingTurns = computed(() => !selectedImage.value && !selectedModel.value && zoneKinds.value.length > 1)
const ZONE_TURN_MS = 3000
const turnShowsColour = ref(false)
let zoneTurnTimer = 0
watch(takingTurns, (on) => {
  window.clearInterval(zoneTurnTimer)
  turnShowsColour.value = false
  if (on) zoneTurnTimer = window.setInterval(() => (turnShowsColour.value = !turnShowsColour.value), ZONE_TURN_MS)
}, { immediate: true })
onBeforeUnmount(() => window.clearInterval(zoneTurnTimer))
/** The disc's zones follow the selection: colour or crop-only for a picture, depth for a model,
 * and when neither is picked whatever the position holds, depth and colour in turn if both. */
const zones = computed<ZoneKind>(() => {
  if (selectedImage.value) return selectedImage.value.colour ? 'colour' : 'crop'
  if (selectedModel.value) return 'depth'
  return zoneKinds.value[turnShowsColour.value ? 1 : 0] ?? 'crop'
})
const isCropped = computed(() => hasActiveCrop(position.value))
/** Thumbnails and tone hints, by path. */
const pictures = ref<Record<string, ArtworkAnalysis>>({})
const smallPictures = computed<Record<string, string>>(() => Object.fromEntries(Object.entries(pictures.value).map(([p, a]) => [p, a.thumbnail])))
const thumbnails = computed(() => ({ ...smallPictures.value, ...sharp.value }))
const allImagePaths = computed(() => [...new Set(filesIn(scene.value.positions).pictures.map((f) => f.path))])
watch(() => allImagePaths.value.join('\n'), async (joined) => {
  for (const path of joined ? joined.split('\n') : []) {
    if (pictures.value[path]) continue
    try {
      pictures.value[path] = await call<ArtworkAnalysis>('analyze_artwork', { imagePath: path })
    } catch {
      // Shown as missing when the scene is opened; a picture gone since keeps a blank thumbnail.
      // A text can be drawn again: undoing past a save asks for one the save cleared away.
      const gone = scenePictures.value.filter((i) => i.path === path && i.text)
      if (!gone.length) continue
      const drawn = await drawDiscText(gone[0].text!, gone[0].colour).catch(() => null)
      if (drawn) for (const i of gone) Object.assign(i, drawn)
    }
  }
}, { immediate: true })

/** How near the parts of each relief's picture are, by path: the editor raises it by them. */
const reliefDepths = shallowReactive(new Map<string, DepthMap>())
/** How the relief `i` is raised in the editor, as the controls ask. Bent or repeated, or its depth not there, it shows its frames. */
function raisedBy(i: HoloImage): ReliefLook | undefined {
  const path = reliefIn(i)?.path
  return path && !i.ring && !i.repeat && reliefDepths.has(path) && pictures.value[path] ? reliefOf(i)! : undefined
}
const flatReliefs = () => scenePictures.value.flatMap((i) => reliefIn(i)?.path ?? []).filter((p) => !reliefDepths.has(p))
let readingDepths = false
// Worked out again for a design just opened, one at a time; again too once the depth model is installed.
watch([() => flatReliefs().join('\n'), depthModel], async () => {
  if (readingDepths) return
  readingDepths = true
  const failed = new Set<string>()
  for (let path; (path = flatReliefs().find((p) => !failed.has(p))); ) {
    // Without the depth model, or its picture gone, it stays flat.
    await readDepth(path).then((d) => reliefDepths.set(path!, d), () => failed.add(path!))
  }
  readingDepths = false
}, { immediate: true })

/** Read these picture files, keeping their thumbnails. */
async function readPictures(files: string[]): Promise<ArtworkAnalysis[]> {
  const read = await Promise.all(files.map((f) => call<ArtworkAnalysis>('analyze_artwork', { imagePath: f })))
  files.forEach((f, k) => (pictures.value[f] = read[k]))
  return read
}
/** Name order, frame 2 before frame 10. */
const byName = (a: string, b: string) => a.localeCompare(b, undefined, { numeric: true })

/** Add the pictures picked, in name order. */
async function addImage() {
  const files = (await pickImages()).sort(byName)
  if (files.length) await addImagePaths(files)
}

/** Several pictures at once: asking whether they are frames of one animation. */
const imagesAsk = shallowRef<{ count: number; answer: (as: ImagesAs | null) => void } | null>(null)
function askImages(count: number): Promise<ImagesAs | null> {
  return new Promise((resolve) => {
    imagesAsk.value = { count, answer: (as) => { imagesAsk.value = null; resolve(as) } }
  })
}

/** Add pictures, each an item of its own and all of one size, filling the disc when the position had none; or as one animation, if they are its frames. */
async function addImagePaths(files: string[]) {
  const into = position.value.id
  // Seen from every angle there is no tilt to animate.
  const as = files.length > 1 && !position.value.spin ? await askImages(files.length) : 'apart'
  if (!as) return
  try {
    const read = await readPictures(files)
    if (as === 'sequence') {
      addAnimation(groupNow(into), fileName(files[0]), files.map((path, k) => ({ path, name: fileName(path), width: read[k].width, height: read[k].height })), read[0])
      return
    }
    pushHistory()
    const q = groupNow(into)
    const fill = !q.items.some(isPicture)
    files.forEach((f, k) => {
      const l = makeLayer(f, read[k], fill)
      q.items.unshift({ ...l, invert: false, kind: 'picture', visible: true, colour: true })
    })
    selectItems([q.items[0].id])
    tab.value = 'edit'
  } catch (e) {
    notifyError(e)
  }
}

/** Adds one picture showing `frames` in turn as the disc tilts; `first` is what was read of the first. */
function addAnimation(q: HoloPosition, name: string, frames: (Pick<Layer, 'path' | 'width' | 'height'> & { name?: string })[], first: ArtworkAnalysis, made?: VideoMade) {
  pushHistory()
  const img: HoloImage = { ...makeLayer(frames[0].path, first, !q.items.some(isPicture)), name, invert: false, kind: 'picture', visible: true, colour: false }
  const [lead] = frameRows(img)
  setFrames(img, frames.map((f) => ({ ...lead, ...f, id: crypto.randomUUID() })))
  if (made) img.made = made
  q.items.unshift(img)
  selectItems([img.id])
  tab.value = 'edit'
}

// ---- A video, as a tilt animation ----
/** The video a part is being picked of, for a new item or in place of the part the item `id` shows. */
const videoAsk = ref<{ path: string; id?: string; was?: VideoClip } | null>(null)
async function addVideo() {
  const file = await pickVideo()
  if (file) openVideoDialog(file)
}
function openVideoDialog(file: string) {
  if (position.value.spin) notifyError(t('video.spin'))
  else videoAsk.value = { path: file }
}
function repickClip(img: HoloImage) {
  if (img.made?.kind !== 'video') return
  const { path, startS, endS } = img.made
  videoAsk.value = { path, id: img.id, was: { startS, endS, frames: framesOf(img).length } }
}
/** Another file in its place: the video may have been moved. */
async function otherVideo() {
  const path = await pickVideo()
  if (path && videoAsk.value) videoAsk.value = { ...videoAsk.value, path }
}
/** Takes the frames, then adds them where the user was, or gives them to the item they are for. */
async function takeVideo(video: OpenVideo, clip: VideoClip, going: (done: number) => void) {
  const { path, id } = videoAsk.value!
  const into = position.value.id
  const frames = await takeFrames(video, clip, going)
  const read = await readPictures(frames.map((f) => f.path))
  // Given up meanwhile, nothing is added.
  going(frames.length)
  videoAsk.value = null
  const made: VideoMade = { kind: 'video', path, startS: clip.startS, endS: clip.endS }
  const img = scenePictures.value.find((i) => i.id === id)
  if (img) {
    // Placed and toned as it is.
    pushHistory()
    const [lead] = frameRows(img)
    setFrames(img, frames.map((f) => ({ ...lead, ...f, id: crypto.randomUUID() })))
    img.made = made
    return
  }
  addAnimation(scene.value.positions.find((x) => x.id === into && !x.spin) ?? position.value, video.name, frames, read[0], made)
}

// ---- Depth: a still picture that turns as the disc tilts ----
const { reliefOf, makeRelief, changeRelief, setDepth, flatten, reliefBusy } = useRelief({
  pictures: () => scenePictures.value,
  acrossMm: () => 2 * radii.value.outer,
  read: readPictures,
  step: pushHistory,
  failed: (e) => notifyError(e),
})
/** The picture waiting for the depth model to be installed. */
const depthFor = ref('')
async function giveDepth(id: string) {
  if (!(await readDepthModel())) {
    depthFor.value = id
    return
  }
  try {
    const img = scenePictures.value.find((i) => i.id === id)
    await makeRelief(id, (img && reliefOf(img)) ?? DEFAULT_RELIEF)
  } catch (e) {
    notifyError(e)
  }
}
/** Setting it takes the depth model as making it did, and the design may come from where there was one. */
async function setRelief(id: string, change: Partial<ReliefLook>) {
  if (depthModel.value || (await readDepthModel())) changeRelief(id, change)
  else depthFor.value = id
}
function installForDepth(from: string | null) {
  const id = depthFor.value
  depthFor.value = ''
  installDepthModel(from, () => void giveDepth(id))
}

// ---- Text ----
/** Halfway across the picture's band, mm: where a text starts. */
const midMm = computed(() => (radii.value.inner + radii.value.outer) / 2)
const NEW_TEXT_MM = 6

async function addText() {
  const into = position.value.id
  const text: DiscText = { text: t('holo.textSample'), font: 'sans', outline: 0.1 }
  try {
    const across = 2 * radii.value.outer
    const img = await newText(text, { sizeMm: NEW_TEXT_MM, radiusMm: 0, deg: 0, inward: false }, across)
    img.y = -midMm.value / across
    await readPictures([img.path])
    pushHistory()
    groupNow(into).items.unshift(img)
    selectItems([img.id])
    tab.value = 'edit'
  } catch (e) {
    notifyError(e)
  }
}

/** The text being drawn again, so that a change made meanwhile adds to it and is drawn instead. */
let drawing: { id: string; text: DiscText; step: boolean } | null = null
/** Draw the selected text again with `change`, its letters staying the size they are and where they are. */
async function changeText(change: Partial<DiscText>, step: boolean) {
  const at = selectedImage.value
  if (!at?.text) return
  const before = drawing?.id === at.id ? drawing : null
  const now = { id: at.id, text: { ...(before ?? { text: at.text }).text, ...change }, step: step || !!before?.step }
  drawing = now
  try {
    // A slider asks more often than a long line can be drawn: only the last ask in a frame is.
    await new Promise(requestAnimationFrame)
    if (drawing !== now) return
    const drawn = await drawDiscText(now.text, at.colour)
    await readPictures([drawn.path])
    const img = scenePictures.value.find((i) => i.id === now.id)
    if (drawing !== now || !img?.text) return
    if (now.step) pushHistory()
    const across = 2 * radii.value.outer
    const place = textPlace(img, img.text, across)
    Object.assign(img, drawn, { name: now.text.text, text: now.text })
    layText(img, now.text, place, across)
  } catch (e) {
    notifyError(e)
  } finally {
    if (drawing === now) drawing = null
  }
}

/** A copy of a model or a picture, nudged aside so it can be told apart. */
function copyOfItem(item: HoloItem): HoloItem {
  const copy = itemUnderNewIds(item)
  if (copy.kind === 'model') copy.positionMm[0] = round1(copy.positionMm[0] + 6)
  // Along an arc, aside is further round it.
  else if (copy.text && copy.ring) copy.rotationDeg = wrapDeg(copy.rotationDeg + 15)
  else for (const f of framesOf(copy)) nudge(f)
  return copy
}

/** Copy these models and pictures, each just above its own, as one step; the copies are then the ones picked. */
function duplicateItems(ids: string[]) {
  const originals = ids.flatMap((id) => {
    const q = positionOf(scene.value, id)
    const item = q?.items.find((i) => i.id === id)
    return q && item ? [{ q, item }] : []
  })
  if (!originals.length) return
  pushHistory()
  const copies = originals.map(({ q, item }) => {
    const copy = copyOfItem(item)
    q.items.splice(q.items.indexOf(item), 0, copy)
    return copy
  })
  selectItems(copies.map((c) => c.id))
}

/** Delete these models and pictures as one step; what is selected goes to the next of them only when none of it is left. */
function deleteItems(ids: string[]) {
  const [lead, ...more] = selected.value.items
  const next = lead && [lead, ...more].every((id) => ids.includes(id)) ? heir('item', [lead, ...ids.filter((id) => id !== lead)]) : null
  pushHistory()
  for (const id of ids) removeItem(scene.value, id)
  if (next) click(next)
}

function resetPicture() {
  const img = selectedImage.value
  if (!img) return
  pushHistory()
  const layers = selectedFrame.value === null ? framesOf(img) : [framesOf(img)[selectedFrame.value]]
  for (const l of layers) resetPlacement(l, position.value.items.find(isPicture) === img)
  placeRelief(img, 2 * radii.value.outer)
}

function invertPicture() {
  if (!editLayer.value) return
  pushHistory()
  editLayer.value.invert = true
}

const toneOptions = computed(() => dvdTones.map(value => ({ value, label: t(`holo.tone.${value}`) })))
function setDvdTone(choice: string) {
  const tone = dvdTones.find(v => v === choice)
  if (!tone) return
  const images = pickedPictures.value.filter(i => !i.colour && !isAnimation(i) && !reliefOf(i))
  if (images.every(i => (i.dvdTone ?? 'original') === tone)) return
  for (const img of images) img.dvdTone = tone === 'original' ? undefined : tone
}

async function setPicturesColour(colour: boolean) {
  // An animation picked with them stays grey; a text is drawn again in the new mode.
  const imgs = pickedPictures.value.filter((i) => !isAnimation(i))
  if (imgs.every((i) => i.colour === colour)) return
  pushHistory()
  for (const i of imgs) i.colour = colour
  for (const i of imgs) {
    if (!i.text) continue
    try {
      const drawn = await drawDiscText(i.text, colour)
      await readPictures([drawn.path])
      // The scene may have been stepped back while the text was drawing.
      const img = scenePictures.value.find((x) => x.id === i.id)
      if (img?.colour === colour) Object.assign(img, drawn)
    } catch (e) {
      notifyError(e)
    }
  }
}

/** What the place and tone controls change: the picked frame, the whole animation, or the picture. */
const editLayer = computed<Layer | null>(() => {
  const img = selectedImage.value
  if (!img || !isAnimation(img)) return img
  return selectedFrame.value === null ? wholeOf(img) : framesOf(img)[selectedFrame.value]
})

// ---- An animation's frames ----
/** The one whose frames are listed. */
const expandedId = ref<string | null>(null)
/** Pick a frame to place and tone it on its own; the preview tilts to it. */
function pickFrame(img: HoloImage, k: number) {
  selectFrame(img.id, frameRows(img)[k].id)
  previewT.value = frameTime(k, framesOf(img).length)
}
function removeFrame(img: HoloImage, id: string) {
  pushHistory()
  setFrames(img, frameRows(img).filter((f) => f.id !== id))
}
/**
 * Pictures picked to follow `img` as frames, in name order: a still picture becomes a tilt
 * animation, grey as a transform model is. Each new frame starts placed and toned as the last.
 */
async function addFrames(img: HoloImage) {
  const picked = (await pickImages()).sort(byName)
  if (!picked.length) return
  const rows = frameRows(img)
  if (rows.length + picked.length > MAX_ANIMATION_FRAMES) {
    notifyError(t('holo.framesTooMany', { n: MAX_ANIMATION_FRAMES }))
    return
  }
  try {
    const read = await readPictures(picked)
    const last = rows[rows.length - 1]
    pushHistory()
    setFrames(img, [...rows, ...picked.map((path, k) => ({ ...last, id: crypto.randomUUID(), path, name: fileName(path), width: read[k].width, height: read[k].height }))])
    expandedId.value = img.id
  } catch (e) {
    notifyError(e)
  }
}

// ---- A copy as frames ----
const copying = ref(false)
/** The model, relief or video `item` as a plain sequence: a copy of what it shows now, which no longer follows it. */
async function framesOfItem(item: HoloItem): Promise<HoloImage> {
  let copy: HoloImage
  if (isModel(item)) {
    const { frames, x, y, size, width, height } = await call<{ x: number; y: number; size: number; width: number; height: number; frames: string[] }>('model_frames', { object: item, preset: previewPreset(s.preset, designSize.value) })
    const [first] = await readPictures(frames)
    // Its pixels are the disc's own cells: blended, its edge would pale.
    copy = { ...makeLayer(frames[0], first, false), invert: false, kind: 'picture', visible: true, colour: false }
    const lead = { ...frameRows(copy)[0], x, y, size, width, height, pixelated: true }
    setFrames(copy, frames.map((path) => ({ ...lead, id: crypto.randomUUID(), path })))
  } else {
    copy = itemUnderNewIds(item) as HoloImage
    delete copy.made
  }
  copy.name = t('holo.framesCopyName', { name: item.name })
  copy.visible = true
  return copy
}
/** Put a copy as frames just above the item `id`, which it takes the place of. */
async function copyAsFrames(id: string) {
  const held = () => positionOf(scene.value, id)?.items.find((i) => i.id === id)
  const item = held()
  if (!item || copying.value) return
  copying.value = true
  try {
    const copy = await framesOfItem(item)
    const now = held()
    if (!now) return
    pushHistory()
    const { items } = positionOf(scene.value, id)!
    items.splice(items.indexOf(now), 0, copy)
    now.visible = false
    selectItems([copy.id])
    expandedId.value = copy.id
  } catch (e) {
    notifyError(e)
  } finally {
    copying.value = false
  }
}

/** The experimental dead-zone carriers, for the whole design; off is left unsaved. */
function setDeadZoneCarriers(on: boolean) {
  pushHistory()
  if (on) scene.value.deadZoneCarriers = true
  else delete scene.value.deadZoneCarriers
}

/** Target brightness scale for the selected colour picture; the default is left unsaved. */
function setPicturesExposure(v: number) {
  const next = Math.round(v * 20) / 20
  for (const img of pickedPictures.value) {
    if (!img.colour) continue
    if (next === DEFAULT_PICTURE_EXPOSURE) delete img.exposure
    else img.exposure = next
  }
}

function setNeutral(v: number) {
  for (const q of pickedPositions.value) q.neutral = Math.round(v * 100) / 100
}

function toggleVisibility(ids: string[], visible: boolean) {
  pushHistory()
  for (const o of [...sceneModels.value, ...scenePictures.value]) if (ids.includes(o.id)) o.visible = visible
}

/** Whether the keys, the toolbar and the menu have something to copy or delete. */
const hasSelection = computed(() => selected.value.items.length > 0 || !!selectedCrop.value)
function deleteSelected() {
  if (selected.value.items.length) deleteItems(selected.value.items)
  else if (selected.value.cropId) removeCrop(selected.value.cropId)
}
function duplicateSelected() {
  if (selected.value.items.length) duplicateItems(selected.value.items)
  else if (selected.value.cropId) duplicateCrop(selected.value.cropId)
}

function resetModel() {
  const obj = selectedModel.value
  if (!obj) return
  pushHistory()
  const place = defaultObjectPlacement(s.preset, 0, designSize.value)
  obj.positionMm = [...place.positionMm] as Vec3
  obj.rotationDeg = [...place.rotationDeg] as Vec3
  obj.scaleMm = [...place.scaleMm] as Vec3
}

function onTransformChange(payload: { id: string; positionMm: Vec3; rotationDeg: Vec3; scaleMm: Vec3 }) {
  if (payload.id === LAMP_ID) {
    editedLight.value.setLight({ lampMm: payload.positionMm })
    return
  }
  const obj = sceneModels.value.find((o) => o.id === payload.id)
  if (!obj) return
  obj.positionMm = payload.positionMm
  obj.rotationDeg = payload.rotationDeg
  obj.scaleMm = payload.scaleMm
}

/** A picture moved, turned or sized with the handles in the 3D view. */
function onImageTransform(p: { id: string; x: number; y: number; size: number; stretchX: number; stretchY: number; rotationDeg: number }) {
  const img = scenePictures.value.find((i) => i.id === p.id)
  if (!img) return
  // An animation's handles are on the frame drawn: picked in the list it moves alone, else all move with it.
  const spinning = scene.value.positions.some((q) => q.spin && q.items.includes(img))
  const drawn = isAnimation(img) && !spinning ? frameDrawn(img) : img
  const alone = img.id === selectedImage.value?.id && selectedFrame.value !== null
  const target = isAnimation(img) && !alone ? wholeOf(img, drawn) : drawn
  Object.assign(target, { x: p.x, y: p.y, size: p.size, stretchX: p.stretchX, stretchY: p.stretchY, rotationDeg: p.rotationDeg })
}


// ---- Light ----
const light = useSceneLight({ scene, position: () => position.value, picked: () => pickedPositions.value, pushHistory })
/** The light on the disc being edited: the shown group's, or the global one while that is being set. */
const editedLight = computed(() => (openGroup.value === 'lighting' ? light.global : light.group))
const lightOpen = computed(() => openGroup.value === 'lighting' || (openGroup.value === 'positions' && positionPart.value === 'light'))
const lightScopes = computed(() => [
  { value: 'global', label: t('holo.lightGlobal') },
  { value: 'own', label: t('holo.lightOwn') },
])
/** How many groups are under the global light. */
const followingLight = computed(() => scene.value.positions.filter((q) => !q.lampMm).length)

// A scene from before the light was saved with it takes the usual one.
watch(scene, (sc) => {
  sc.lampMm ??= [...LAMP_HELD_MM]
  sc.distanceMm ??= DEFAULT_DISTANCE_MM
}, { immediate: true })

// ---- Designs: a folder holding design.json and every file the design uses ----
/** The design's folder, once saved or opened. */
const designDir = ref<string | null>(null)
/** The scene as last saved, opened or started, to tell unsaved changes. */
const savedScene = ref('')
/** The scene as text in one key order, so an undo that rebuilds it in another still matches. */
const sceneText = (sc: HoloScene) => JSON.stringify(cloneScene(sc))
const markSaved = () => (savedScene.value = sceneText(scene.value))
/** Changed since last saved, opened or started from a template. */
const dirty = computed(() => sceneText(scene.value) !== savedScene.value)
// Nothing is open at the start: the empty scene is the baseline, not an unsaved change.
markSaved()
/** The name given to a design not yet saved: the save dialog starts from it. */
const draftName = ref('')
const designName = computed(() => (designDir.value ? fileName(designDir.value) : draftName.value || t('holo.untitled')))

// ---- The start list: new from a template, open a folder, or one opened or saved before ----
/** The list shows instead of the editor: on first coming to the designer, and once a design is closed. */
const home = ref(true)
/** Back to the list with nothing open; unsaved changes are asked about first (`guardUnsaved`). */
function closeDesign() {
  const empty = emptyScene()
  scene.value = empty
  selectGroup(empty.positions[0].id)
  designDir.value = null
  draftName.value = ''
  title.value?.cancel()
  missingFiles.value = []
  clearHistory()
  markSaved()
  tab.value = 'edit'
  home.value = true
  void loadRecents()
}
/** The editor, once a design is in it. */
function enterDesign() {
  home.value = false
}
/** Something that would replace the design, waiting for the user to let unsaved changes go. */
const pendingDiscard = ref<null | (() => void)>(null)
function guardUnsaved(then: () => void) {
  if (dirty.value) pendingDiscard.value = then
  else then()
}
function discardAndGo() {
  const then = pendingDiscard.value
  pendingDiscard.value = null
  then?.()
}
/** What waits for the save dialog to finish saving; dropped if it is cancelled. */
let afterSave: (() => void) | null = null
/** Save first, then go on: straight into the design's folder, or through the save dialog. */
async function saveAndGo() {
  const then = pendingDiscard.value
  pendingDiscard.value = null
  if (!then) return
  if (designDir.value) {
    if (await commitSaveDesign(designDir.value)) {
      await thumbsWritten()
      then()
    }
    return
  }
  afterSave = then
  await openSaveDialog(false)
}

// Closing the window or quitting with unsaved changes asks here first.
watch(dirty, (d) => void call('set_unsaved', { unsaved: d }).catch(() => {}), { immediate: true })
const quitApp = () => void call('quit_app')
let unlistenQuit: (() => void) | null = null
void on('app://confirm-quit', () => {
  if (!dirty.value) return quitApp()
  s.view = 'holo'
  pendingDiscard.value = quitApp
}).then((u) => (unlistenQuit = u))

function setDescription(text: string) {
  if (text === (scene.value.description ?? '')) return
  pushHistory()
  if (text) scene.value.description = text
  else delete scene.value.description
}

/** Moves every path inside the folder `from` to the folder `to`, wherever the design keeps one. */
function rebaseDesign(from: string, to: string) {
  const rebase = (p: string) => (p === from || p.startsWith(`${from}/`) || p.startsWith(`${from}\\`) ? to + p.slice(from.length) : p)
  const apply = (sc: HoloScene) => {
    const { models, pictures } = filesIn(sc.positions)
    for (const f of [...models, ...pictures]) f.path = rebase(f.path)
  }
  apply(scene.value)
  undoStack.value.forEach(apply)
  redoStack.value.forEach(apply)
  // What was loaded for the old paths is the same for the new.
  for (const [k, v] of [...meshCache]) if (rebase(k) !== k) meshCache.set(rebase(k), v)
  for (const k of Object.keys(pictures.value)) if (rebase(k) !== k) pictures.value[rebase(k)] = pictures.value[k]
  // The saved copy moves too, so a rename alone is not a change.
  if (savedScene.value) {
    const saved = JSON.parse(savedScene.value) as HoloScene
    apply(saved)
    savedScene.value = JSON.stringify(saved)
  }
}

/** Before it is saved a name is only remembered; after, it is the folder's. */
async function renameDesign(name: string) {
  const old = designDir.value
  if (!old) {
    draftName.value = name === t('holo.untitled') ? '' : name
    return
  }
  if (name === fileName(old)) return
  try {
    const next = await call<string>('design_rename', { dir: old, name })
    rebaseDesign(old, next)
    designDir.value = next
    void loadRecents()
    notifySuccess(t('holo.renamed', { name: fileName(next) }))
  } catch (e) {
    notifyError(e)
  }
}

// ---- Templates: a design saved to the app's own folder, to start new ones from ----
const templateOverwrite = ref('')
/** Saves the design as a template named after it, asking first before replacing one. */
async function saveAsTemplate(overwrite = false) {
  const name = designName.value.trim()
  templateOverwrite.value = ''
  const error = designNameError(name)
  if (error) {
    notifyError(error)
    return
  }
  try {
    if (!overwrite) {
      const kept = await call<LocalTemplate[]>('design_templates')
      if (kept.some((u) => !u.source && u.name.toLowerCase() === name.toLowerCase())) {
        templateOverwrite.value = name
        return
      }
    }
    await call('design_template_save', { name, scene: cloneScene(scene.value) })
    notifySuccess(t('holo.templateSaved', { name }))
  } catch (e) {
    notifyError(e)
  }
}

/**
 * A submission to the community library: the app writes the package and opens the form, the user
 * drops the package in and sends it. Nothing is sent from here.
 */
async function submitTemplate() {
  const name = designName.value.trim()
  const description = scene.value.description ?? ''
  // The picture shows the design, not what is selected in it.
  tab.value = 'edit'
  selectGroup()
  await nextTick()
  await viewportRef.value?.loaded()
  const thumb = (await designThumb(512)) ?? ''
  if (!thumb) {
    notifyError(t('holo.submitNoPicture'))
    return
  }
  const sc = cloneScene(scene.value)
  try {
    const file = await call<string>('community_export', { scene: sc, name, description, thumb })
    await revealPath(file)
    await openInBrowser(submissionUrl(name, description))
    notifySuccess(t('holo.submitReady'))
  } catch (e) {
    notifyError(e)
  }
}

const saveDialog = ref<{ asNew: boolean; location: string } | null>(null)
async function openSaveDialog(asNew: boolean) {
  if (!saveDialog.value) saveDialog.value = { asNew, location: s.designLocation || (await defaultDesignLocation()) }
}
/** Saved, and what waited for that has gone on, or given up, and it is dropped. */
function closeSaveDialog() {
  saveDialog.value = null
  afterSave = null
}

/** The scene's weights once its solve has caught up with it; null when there is nothing to solve. */
async function settledWeights(): Promise<ArrayBuffer | null> {
  clearTimeout(previewTimer)
  while (solvedVersion !== sceneVersion) {
    if (solving) await new Promise((r) => setTimeout(r, 50))
    else await solveScene()
  }
  return weights.value
}

/** What the solved disc at `q` is drawn from, once the solve has caught up; null with nothing to solve. */
async function solvedLook(q: HoloPosition): Promise<SimulatedLook | null> {
  const solved = await settledWeights()
  if (solveError) throw solveError
  return solved && tables.value
    ? { weights: solved, tables: tables.value, innerRadiusMm: radii.value.inner, outerRadiusMm: radii.value.outer, turnDeg: q.spin ? 0 : q.phiDeg, ...lightOf(scene.value, q) }
    : null
}

// ---- Renders: the disc as a picture of any size, or a sequence across its tilt ----
const { renders, rendering, sharp } = useRenders({
  viewport: viewportRef,
  solved: solvedLook,
  pictures: () => drawnPictures.value,
})
const renderOpen = ref(false)
const renderBusy = ref(false)
/** The dialog's own picture, px square: sharp on any screen. */
const RENDER_PREVIEW_PX = 500
async function renderPreview(look: RenderLook): Promise<string> {
  for await (const shot of renders(position.value, { look, px: RENDER_PREVIEW_PX })) return shot.toDataURL('image/png')
  throw t('render.noView')
}
async function saveRender({ look, px, frames }: RenderChoice) {
  const name = `${designName.value}-${t(`render.${look}`)}`
  const q = position.value
  if (frames) {
    const parent = await pickFolder()
    if (!parent) return
    renderOpen.value = false
    const tiltsDeg = tiltsAcross(tiltOf(q) ?? DEFAULT_SWEEP_DEG, frames)
    let folder = ''
    p.open({
      title: () => t('render.sequence'),
      note: name,
      writes: false,
      doneMessage: () => t('render.sequenceDone', { n: frames, name: fileName(folder) }),
      steps: [{
        label: () => t('render.drawing'),
        estimate: () => (frames * px * px) / 1.5e7,
        run: async (ctx) => {
          await saveShots(renders(q, { look, px, tiltsDeg }), parent, name, (done, dir) => {
            folder = dir
            if (p.stopping) throw CANCELLED
            ctx.report((100 * done) / frames)
          })
        },
      }],
      onDone: () => void revealPath(folder),
    })
    return
  }
  const out = await pickPngSave(`${name}.png`)
  if (!out) return
  renderBusy.value = true
  try {
    for await (const shot of renders(q, { look, px })) await call('render_save', { path: out, png: shot.toDataURL('image/png') })
    renderOpen.value = false
    notifySuccess(t('render.saved', { name: fileName(out) }))
  } catch (e) {
    notifyError(e)
  } finally {
    renderBusy.value = false
  }
}

/** The design's picture (holo/designThumb), `px` square, as a PNG data URL; null before the view is up. */
async function designThumb(px: number): Promise<string | null> {
  const shot = await designShots(Math.round(px * THUMB_DISC))
  return shot ? composeThumb(shot.design, shot.simulated, px) : null
}

/** The design's disc face on, `px` square: as designed, and as solved and seen once the solve is done. */
async function designShots(px: number) {
  return viewportRef.value?.portraits(px, await solvedLook(position.value).catch(() => null)) ?? null
}

/** A saved design's two thumbnails, one disc each, made once its solve is done; a failure only leaves the old ones. */
async function keepThumb(dir: string) {
  try {
    const version = sceneVersion
    const q = position.value
    const turnDeg = q.spin ? 0 : q.phiDeg
    const lit = lightOf(scene.value, q)
    // As designed, at once: whatever comes after saving (closing, opening another) changes the view.
    const now = viewportRef.value?.portraits(THUMB_PX, null)
    if (!now) return
    // As seen: from the solve of this very design, already done or done soon; else it waits for the next save.
    const solved = solvedVersion === version ? weights.value : await Promise.race([settledWeights(), wait(SEEN_WAIT_MS).then(() => null)])
    const look = solved && tables.value && sceneVersion === version
      ? { weights: solved, tables: tables.value, innerRadiusMm: radii.value.inner, outerRadiusMm: radii.value.outer, turnDeg, ...lit }
      : null
    const seen = look ? viewportRef.value?.portraits(THUMB_PX, look)?.simulated : null
    await call('design_thumb_save', { dir, png: now.design.toDataURL('image/png'), seen: seen?.toDataURL('image/png') ?? null })
  } catch {
    // The design is saved; its pictures are only for the list of designs.
  }
}

/** A design just opened may have been changed outside the app: its thumbnails are made again once the view has drawn it, unless it is being changed already. */
async function refreshThumbs(dir: string) {
  await nextTick()
  await wait(THUMB_SETTLE_MS)
  if (designDir.value === dir && !dirty.value) thumbing = keepThumb(dir)
}
/** How long an opened design is given to draw its models and pictures, ms. */
const THUMB_SETTLE_MS = 600

/** How long a saved design's look is waited for, ms, while its solve finishes. */
const SEEN_WAIT_MS = 4000
const wait = (ms: number) => new Promise<void>((done) => setTimeout(done, ms))
/** The last save's thumbnails, being made. */
let thumbing: Promise<void> = Promise.resolve()
/** Before leaving a design just saved, or quitting: its thumbnails written, or a little patience spent. */
const thumbsWritten = () => Promise.race([thumbing, wait(3000)])

/** A thumbnail's side, px: the list shows it at 36, so this is sharp on any screen. */
const THUMB_PX = 128

const isDev = import.meta.env.DEV
/** Development: the current design's picture, large, written to the cache and shown in Finder. */
async function devThumb() {
  try {
    const png = await designThumb(1024)
    if (!png) return
    await revealPath(await call<string>('dev_image_save', { png }))
  } catch (e) {
    notifyError(e)
  }
}

async function commitSaveDesign(dir: string, rememberLocation?: string): Promise<boolean> {
  try {
    const sent = cloneScene(scene.value)
    const saved = validateScene(await call<HoloScene>('design_save', { dir, scene: sent }))
    // Only the paths change: they now point at the copies inside the folder.
    // The design may have moved on while it was saved: what has another file since keeps that one.
    const files = (sc: HoloScene) => Object.values(filesIn(sc.positions)).flat()
    const copies = files(saved)
    const copyOf = new Map(files(sent).map((f, k) => [f.path, copies[k].path]))
    for (const f of files(scene.value)) f.path = copyOf.get(f.path) ?? f.path
    // Read again if undoing brings it back: the save clears what the design no longer uses.
    const used = new Set(filesIn(scene.value.positions).pictures.map((f) => f.path))
    for (const path of Object.keys(pictures.value)) if (!used.has(path)) delete pictures.value[path]
    await ensureMeshesLoaded(sceneModels.value)
    designDir.value = dir
    if (rememberLocation) s.designLocation = rememberLocation
    markSaved()
    notifySuccess(t('holo.saved', { name: fileName(dir) }))
    thumbing = keepThumb(dir)
    const next = afterSave
    afterSave = null
    if (next) {
      await thumbsWritten()
      next()
    }
    return true
  } catch (e) {
    notifyError(e)
    return false
  }
}

/** Save into the design's folder, or open the save dialog when there is none yet or `asNew`. */
async function saveDesign(asNew = false) {
  if (!asNew && designDir.value) {
    await commitSaveDesign(designDir.value)
    return
  }
  await openSaveDialog(asNew)
}

async function openDesign() {
  const path = await pickDesign()
  if (path) await openDesignAt(path)
}

/** A design being read and drawn, step by step: its own file, each file it uses, and the view. */
const loading = ref<Loading | null>(null)
const opening = computed(() => !!loading.value)
async function whileOpening<T>(work: () => Promise<T>): Promise<T> {
  loading.value = { done: 0, total: 1 }
  try {
    return await work()
  } finally {
    loading.value = null
  }
}
const stepDone = () => {
  if (loading.value) loading.value.done++
}

/** The editor is up at once, and waits there for the design. */
async function openDesignAt(path: string) {
  if (opening.value) return
  const from = home.value
  await whileOpening(async () => {
    enterDesign()
    try {
      const opened = await call<{ scene: unknown; dir: string | null; thumbsCurrent?: boolean }>('design_open', { path })
      await applyLoadedScene(validateScene(opened.scene), opened.dir)
      notifySuccess(t('holo.opened', { name: fileName(opened.dir ?? path) }))
      if (opened.dir && !opened.thumbsCurrent && !missingFiles.value.length) void refreshThumbs(opened.dir)
    } catch (e) {
      home.value = from
      notifyError(e)
      void loadRecents()
    }
  })
}

const wizardOpen = ref(false)
/** The card the dialog opens on, when something asked for one. */
const wizardPick = ref<string | undefined>()

// The contributor disc asked for from elsewhere (App's thanks): the dialog opens on it.
watch(
  () => s.thanksOpen,
  (asked) => {
    if (!asked) return
    s.thanksOpen = false
    wizardPick.value = 'thanks'
    guardUnsaved(() => (wizardOpen.value = true))
  },
  { immediate: true },
)

/** A new design from the dialog, saved in its folder straight away. A template that cannot be read leaves the dialog open with why. */
async function startDesign(start: DesignStart, target: DesignTarget) {
  await whileOpening(() => loadStart(start))
  if (target.description) scene.value.description = target.description
  draftName.value = target.name
  // Saved first, so a folder that cannot be written keeps the dialog open.
  if (!(await commitSaveDesign(target.dir, target.location))) throw t('wizard.saveFailed')
  wizardOpen.value = false
  enterDesign()
}

async function loadStart(start: DesignStart) {
  const defaultSize: DiscSizeCm = s.preset ? sizeCm(s.preset) : 12
  if (start.kind === 'blank') {
    const fresh = emptyScene(defaultSize)
    fresh.lampMm = [...LAMP_HELD_MM] as Vec3
    fresh.distanceMm = DEFAULT_DISTANCE_MM
    await applyLoadedScene(fresh, null)
  } else if (start.kind === 'thanks') {
    const made = await thanksScene({ login: start.login, others: start.others, outerMm: radii.value.outer, thanks: t('thanks.line'), wreathName: t('thanks.wreath'), lotusName: t('thanks.lotus'), leafName: t('thanks.leaf') })
    const validated = validateScene(JSON.parse(JSON.stringify(made)))
    validated.discSizeCm = defaultSize
    await applyLoadedScene(validated, null)
  } else {
    const opened = await call<{ scene: unknown }>('design_template_open', { name: start.name })
    await applyLoadedScene(validateScene(opened.scene), null)
  }
}

async function applyLoadedScene(loaded: HoloScene, dir: string | null) {
  // All at once: an animation alone can be 40 files. A picture or crop mask is there if it can be read.
  const read: Record<string, ArtworkAnalysis> = {}
  const unread: string[] = []
  const paths = [...new Set(filesIn(loaded.positions).pictures.map((f) => f.path))]
  const models = allModels(loaded)
  if (loading.value) loading.value = { done: 1, total: 2 + new Set(models.map((o) => o.path)).size + paths.length }
  const [missing] = await Promise.all([
    ensureMeshesLoaded(models, stepDone),
    ...paths.map((path) => call<ArtworkAnalysis>('analyze_artwork', { imagePath: path }).then((a) => { read[path] = a }, () => { unread.push(path) }).then(stepDone)),
  ])
  // A relief whose picture is gone is left as the frames it has, which nothing can make again.
  for (const i of allPictures(loaded)) if (i.made?.kind === 'relief' && unread.includes(i.made.path)) delete i.made
  const used = new Set(filesIn(loaded.positions).pictures.map((f) => f.path))
  missing.push(...unread.filter((p) => used.has(p)))
  pictures.value = { ...pictures.value, ...read }
  const missingSet = new Set(missing)
  const positions = loaded.positions.map((q) => ({
    ...q,
    // An animation loses only the frames that are gone, be it the first.
    items: q.items.filter((i) => {
      if (!isPicture(i) || !isAnimation(i)) return !missingSet.has(i.path)
      const rows = frameRows(i)
      const kept = rows.filter((f) => !missingSet.has(f.path))
      if (kept.length && kept.length < rows.length) setFrames(i, kept)
      return kept.length > 0
    }),
    crops: q.crops.filter((c) => c.kind !== 'mask' || !missingSet.has(c.path)),
  }))
  missingFiles.value = missing.map((p) => fileName(p))
  // Everything else as it was read: only what cannot be found is left out.
  scene.value = { ...loaded, positions }
  begin()
  turnedBy.value = 0
  designDir.value = dir
  draftName.value = ''
  title.value?.cancel()
  clearHistory()
  markSaved()
  await nextTick()
  await Promise.race([viewportRef.value?.settled(), wait(DRAWN_WAIT_MS)])
  stepDone()
}
/** How long an opened design's first drawing is waited for, ms: a window out of sight draws nothing. */
const DRAWN_WAIT_MS = 3000


// ---- Drag & drop (HTML5 + Tauri native file drop) ----
const MODEL_EXT_RE = /\.(obj|glb|gltf)$/i
const IMAGE_EXT_RE = /\.(png|jpe?g|webp|bmp|tiff?)$/i
/** Dropped files go in as models, pictures or a video by their extensions, the pictures together; anything else is ignored. */
async function addDropped(files: { path: string; name?: string }[]) {
  // A drop is the system's, not the page's: the tour's shade does not stop it.
  if (tutorialSession.value && tutorialSession.value.step.id !== 'add') return
  if (imagesAsk.value) return
  for (const f of files) if (MODEL_EXT_RE.test(f.path)) await addModelPath(f.path, f.name)
  const images = files.map((f) => f.path).filter((p) => IMAGE_EXT_RE.test(p)).sort(byName)
  if (images.length) await addImagePaths(images)
  const video = files.find((f) => VIDEO_EXT_RE.test(f.path))
  if (video) openVideoDialog(video.path)
}
function onDragOver(e: DragEvent) {
  if (e.dataTransfer?.types.includes('Files')) dropHover.value = true
}
function onDragLeave(e: DragEvent) {
  if (e.currentTarget === e.target) dropHover.value = false
}
async function onDrop(e: DragEvent) {
  dropHover.value = false
  if (home.value || opening.value) return
  const files = Array.from(e.dataTransfer?.files ?? [])
  await addDropped(files.map((f) => ({ path: (f as File & { path?: string }).path ?? f.name, name: fileBaseName(f.name) })))
}

let unlistenTauriDrop: (() => void) | null = null
async function setupTauriFileDrop() {
  if (!('__TAURI_INTERNALS__' in window)) return
  try {
    const { getCurrentWebview } = await import('@tauri-apps/api/webview')
    unlistenTauriDrop = await getCurrentWebview().onDragDropEvent((ev) => {
      if (s.view !== 'holo' || home.value || opening.value) return
      if (ev.payload.type === 'enter' || ev.payload.type === 'over') {
        dropHover.value = true
      } else if (ev.payload.type === 'leave') {
        dropHover.value = false
      } else if (ev.payload.type === 'drop') {
        dropHover.value = false
        void addDropped(ev.payload.paths.map((path) => ({ path })))
      }
    })
  } catch {
    // Webview drop API unavailable; HTML5 fallback remains active.
  }
}

// ---- Preview & Burn pipeline ----
const sceneOptions = () => ({
  distanceMm: scene.value.distanceMm ?? DEFAULT_DISTANCE_MM,
  grid: GRID,
  maxDarkDutyCycle: s.config.maxDarkDutyCycle,
  maxLightDutyCycle: s.config.maxLightDutyCycle,
})

/**
 * Looks at every 8th, 4th, 2nd cell of the full grid, then every cell, as a map loads: each
 * coarse look's cells are the full grid's own, so the finer ones solve only what is new.
 */
const LOOK_STRIDES = [8, 4, 2, 1]
/** How much of the whole time has gone once each look is there, percent: every one takes longer than the last. */
const LOOK_DONE = [6, 15, 35, 100]
/** Told by the solver as it goes: the look's stride and its share done. Many threads tell, so not always in order. */
void on<[number, number]>('solve://progress', ([stride, share]) => {
  if (stride !== solvingStride) return
  const look = LOOK_STRIDES.indexOf(stride)
  const from = LOOK_DONE[look - 1] ?? 0
  previewPercent.value = Math.max(previewPercent.value, Math.floor(from + (LOOK_DONE[look] - from) * share))
})
/** The look being solved for the scene as it is now; 0 when none is. */
let solvingStride = 0
/** A coarse look shows only once the change has taken this long, so a quick one is not seen blurred first. */
const COARSE_AFTER_MS = 100
/** A cell of 0.23 mm, about the length of disc one sync frame takes: finer shows nothing more. */
const GRID = 512
let sceneVersion = 0
let solvedVersion = -1
let solving = false
/** Why the last solve failed; empty when it did not. */
let solveError = ''

/** Solves the scene as it is now, coarse first; a change on the way starts over. */
async function solveScene() {
  if (solving) return
  solving = true
  solveError = ''
  try {
    while (solvedVersion !== sceneVersion) {
      const version = sceneVersion
      // Nothing to solve: what the last scene left must not stay.
      if (!visibleObjects.value.length && !visiblePictures.value.length) {
        weights.value = null
        solvedVersion = version
        break
      }
      const request = { scene: cloneScene(scene.value), options: sceneOptions(), preset: previewPreset(s.preset, designSize.value) }
      previewPercent.value = 0
      previewBusy.value = true
      const deadZoneCarriers = !!request.scene.deadZoneCarriers
      const key = `${request.preset.id} ${request.preset.channelBitLengthNm} ${request.preset.basePitchUm} ${deadZoneCarriers}`
      let fresh = tablesFor === key ? null : await call<ArrayBuffer>('holo_response_tables', { preset: request.preset, deadZoneCarriers })
      // The tables change with the weights solved for them: what is shown until then needs its own.
      const show = (solved: ArrayBuffer) => {
        if (fresh) [tables.value, tablesFor, fresh] = [fresh, key, null]
        weights.value = solved
      }
      const began = performance.now()
      for (const [look, stride] of LOOK_STRIDES.entries()) {
        const options = { ...request.options, stride }
        solvingStride = stride
        const solved = await call<ArrayBuffer>('holo_scene_weights', { ...request, options })
        solvingStride = 0
        if (version !== sceneVersion) break
        previewPercent.value = LOOK_DONE[look]
        if (stride === 1) {
          show(solved)
          solvedVersion = version
        } else if (!weights.value || performance.now() - began >= COARSE_AFTER_MS) {
          show(solved)
        }
      }
    }
  } catch (e) {
    solvedVersion = sceneVersion
    solveError = worded(e)
    notifyError(solveError)
  } finally {
    solving = false
    solvingStride = 0
    previewBusy.value = false
  }
}

/** Something that is burned changed. Worked out in the background too, so the preview is ready. */
function sceneChanged() {
  sceneVersion++
  clearTimeout(previewTimer)
  previewTimer = window.setTimeout(() => void solveScene(), tab.value === 'preview' ? 120 : 500)
}

/** What the disc is made from, read once when asked. Burning makes the image as long as the disc in the drive takes; a file fits any disc of its kind. */
function discImage() {
  const preset = s.preset!
  const sceneSnapshot = cloneScene(scene.value)
  const sceneOpts = sceneOptions()
  // Flat pictures show in any light; a disc of nothing else needs no viewing guide.
  const guidePos = tiltOf(position.value) !== null ? position.value : sceneSnapshot.positions.find((q) => tiltOf(q) !== null) ?? null
  // Counted now, worded when shown, so a change of language reaches the burn page.
  const models = visibleObjects.value.length
  const pictures = visiblePictures.value.length
  const note = () => (models ? t('holo.burnNoteModels', { n: models }) : t('holo.burnNoteImages', { n: pictures }))
  const build = async (path: string, ctx: StepContext, image: ImageFor) => {
    ctx.report(5, () => t('holo.previewSolve'))
    await call('holo_build_scene_iso', { preset, scene: sceneSnapshot, options: sceneOpts, outputIsoPath: path, image })
  }
  return { guidePos, note, build }
}

/** How the burn page shows the disc being looked at: from `guidePos`, or from every position in use once one has a light of its own. */
function viewingOf(guidePos: HoloPosition | null): ViewingSetup[] | undefined {
  const from = (q: HoloPosition): ViewingSetup => ({ tiltDeg: tiltOf(q), ...lightOf(scene.value, q), discOuterMm: physicalOuterOfSize(designSize.value) })
  const used = scene.value.positions.filter((q) => q.items.some((i) => i.visible))
  if (used.some((q) => q.lampMm)) return used.map((q) => ({ ...from(q), group: scene.value.positions.indexOf(q) + 1 }))
  return guidePos ? [from(guidePos)] : undefined
}

/** The design face on, as the editor shows it, for the burn page's disc. */
function designPicture(): DiscPicture | undefined {
  const shot = home.value ? null : viewportRef.value?.portraits(BURN_PICTURE_PX, null)
  return shot ? { image: shot.design, halfMm: portraitHalfMm(physicalOuterOfSize(designSize.value)) } : undefined
}
/** The burn page's design picture, px square: sharp on the stage's disc at any window size. */
const BURN_PICTURE_PX = 1024

/** The design's burn with the calibration selected now; null, having said why, when it cannot be. */
function burnPlan(): BurnPlan | null {
  if (burnReason.value) {
    notifyWarning(burnReason.value)
    return null
  }
  const { note, build } = discImage()
  const preset = s.preset!
  return {
    title: () => t('holo.burnTitle'),
    note,
    fileName: 'holo.iso',
    prepareLabel: () => t('holo.compose'),
    prepare: (path, ctx, sectors) => build(path, ctx, { disc: sectors }),
    mid: preset.mediaId,
    rateIssue: issueOf(preset.id) ?? undefined,
    shareable: preset.id.startsWith('user-') ? preset : undefined,
    onBurned: (record) => s.markBurned(preset, record),
    remake: burnPlan,
  }
}
function burnDesign() {
  const plan = burnPlan()
  if (plan) p.openBurn({ ...plan, viewing: viewingOf(discImage().guidePos), picture: designPicture() })
}

/** The design's image written to a file the user picks; nothing touches a disc. */
async function exportDesignIso() {
  if (burnReason.value) {
    notifyWarning(burnReason.value)
    return
  }
  const out = await pickSavePath(`${designName.value}.iso`)
  if (out) exportIsoTo(out)
}
function exportIsoTo(out: string) {
  const { build } = discImage()
  p.open({
    title: () => t('carve.exportTitle'),
    note: fileName(out),
    writes: false,
    doneMessage: () => t('carve.exported', { name: fileName(out) }),
    steps: [{ label: () => t('holo.compose'), estimate: () => COMPOSE_SECONDS, timing: () => ({ key: 'prepare', scope: 'holo.iso' }), run: (ctx) => build(out, ctx, 'file') }],
  })
}

// ---- An AI assistant's way in (holo/aiTools, mcp.ts) ----
const assistant: AiDesigner = {
  scene, home, dirty, position,
  name: () => designName.value,
  folder: () => designDir.value,
  radii: () => radii.value,
  colourReach: () => colourReach.value,
  readPictures,
  readFiles: async (sc) => {
    const missing = await ensureMeshesLoaded(allModels(sc))
    const unread = [...new Set(filesIn(sc.positions).pictures.map((f) => f.path))].filter((path) => !pictures.value[path])
    await Promise.all(unread.map((path) => readPictures([path]).catch(() => missing.push(path))))
    return missing
  },
  replace: (next) => {
    pushHistory()
    scene.value = next
    void ensureMeshesLoaded(sceneModels.value)
  },
  canUndo: () => undoStack.value.length > 0,
  undo,
  canRedo: () => redoStack.value.length > 0,
  redo,
  missingFiles: () => missingFiles.value,
  asking: () => !!saveDialog.value || !!pendingDiscard.value || wizardOpen.value || !!imagesAsk.value,
  open: openDesignAt,
  openTemplate: async (name, title) => {
    await whileOpening(async () => {
      const opened = await call<{ scene: unknown }>('design_template_open', { name })
      await applyLoadedScene(validateScene(opened.scene), null)
    })
    draftName.value = title
    enterDesign()
    await nextTick()
  },
  save: (dir) => commitSaveDesign(dir),
  location: async () => s.designLocation || (await defaultDesignLocation()),
  start: async (name, size) => {
    const fresh = emptyScene(size)
    fresh.lampMm = [...LAMP_HELD_MM] as Vec3
    fresh.distanceMm = DEFAULT_DISTANCE_MM
    await applyLoadedScene(fresh, null)
    if (!designNameError(name)) draftName.value = name
    enterDesign()
    await nextTick()
  },
  goTo: (id) => {
    showGroup(id)
    turnedBy.value = 0
  },
  show: () => {
    // Not over a burn page or a running job: what is going on there matters more.
    if (s.view !== 'process' && !s.job) s.view = 'holo'
  },
  notBurnable: () => burnReason.value || (canBurn.value ? '' : 'There is nothing visible to burn yet, or it is still being loaded'),
  openBurnPage: burnDesign,
  exportIso: exportIsoTo,
  hasDepthModel: readDepthModel,
  makeRelief,
  framesOfItem,
  tiltDeg: (q) => tiltOf(q) ?? DEFAULT_SWEEP_DEG,
  renders,
}
designerTools.value = { ...createAiTools(assistant), ...createDiscTools(assistant) }
onBeforeUnmount(() => (designerTools.value = null))

const STAGE_ACTIONS: Record<StageAction, () => void> = {
  undo, redo,
  open: () => guardUnsaved(openDesign),
  save: () => void saveDesign(),
  template: () => void saveAsTemplate(),
  render: () => (renderOpen.value = true),
  submit: () => void submitTemplate(),
  close: () => guardUnsaved(closeDesign),
  duplicate: duplicateSelected,
  delete: deleteSelected,
  focus: () => viewportRef.value?.focusSelected(),
  resetCamera: () => viewportRef.value?.resetCamera(),
}

// ---- Keyboard shortcuts ----
function isTypingTarget(el: EventTarget | null): boolean {
  if (!(el instanceof HTMLElement)) return false
  const tag = el.tagName
  return tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || el.isContentEditable
}

function onKeyDown(e: KeyboardEvent) {
  if (s.view !== 'holo' || home.value || opening.value || isTypingTarget(e.target)) return
  const mod = e.metaKey || e.ctrlKey
  const key = e.key.toLowerCase()

  if (mod && key === 'z') {
    e.preventDefault()
    if (e.shiftKey) redo()
    else undo()
    return
  }
  if (mod && key === 'y') {
    e.preventDefault()
    redo()
    return
  }
  if (mod && key === 'd') {
    e.preventDefault()
    duplicateSelected()
    return
  }
  if (mod && key === 's') {
    e.preventDefault()
    void saveDesign(e.shiftKey)
    return
  }
  if (mod && key === 'o') {
    e.preventDefault()
    guardUnsaved(openDesign)
    return
  }
  if (mod || e.altKey) return

  // Like Blender's Tab: back and forth between editing and the preview.
  if (e.key === 'Tab' && !e.shiftKey && !document.querySelector('[role="dialog"]')) {
    e.preventDefault()
    tab.value = tab.value === 'edit' ? 'preview' : 'edit'
    return
  }

  if (tab.value === 'edit') {
    const tool = GIZMOS.find((g) => g.key === key)
    if (tool) { gizmoMode.value = tool.mode; e.preventDefault() }
    else if (key === 'h') { isolate.value = !isolate.value; e.preventDefault() }
    else if (key === 'f' && handleId.value) { viewportRef.value?.focusSelected(); e.preventDefault() }
    else if ((e.key === 'Delete' || e.key === 'Backspace') && hasSelection.value) {
      deleteSelected()
      e.preventDefault()
    }
  }
}

// ---- Reactive persistence & preview watchers ----
watch(scene, sceneChanged, { deep: true })

watch(() => s.preset, sceneChanged, { deep: true })
// Flat pictures are previewed with the burn safety they will be burned with.
watch([() => s.config.maxDarkDutyCycle, () => s.config.maxLightDutyCycle], () => {
  if (visiblePictures.value.length) sceneChanged()
})

watch(tab, async (to) => {
  const turn = lookTurn.value - position.value.phiDeg
  const view = viewportRef.value
  if (to === 'preview') {
    await view?.faceOn(turn, SWING_MS)
    if (tab.value === 'preview') shownTab.value = 'preview'
  } else {
    await view?.faceOn(turn, 0)
    shownTab.value = 'edit'
    // Once the preview has faded out.
    window.setTimeout(() => { if (tab.value === 'edit') void viewportRef.value?.faceOff(SWING_MS) }, 200)
  }
})

// What the guided tour asks for, done by the user or, moving on without doing it, for them.
watch(
  () => [position.value.id, position.value.items.length] as const,
  ([id, n], [was, had]) => {
    if (id === was && n > had) completeTutorialStep('design', 'add')
  },
)
watch(tutorialSession, (now) => {
  if (now?.id === 'design' && now.step.id === 'preview') tab.value = 'preview'
})

watch(tab, () => {
  if (tab.value !== 'preview') return
  completeTutorialStep('design', 'previewTab')
  previewVisited.value = true
  clearTimeout(previewTimer)
  void solveScene()
})

onMounted(async () => {
  s.holo = {
    newDesign: () => guardUnsaved(() => (wizardOpen.value = true)),
    openDesign: () => guardUnsaved(openDesign),
    save: () => void saveDesign(false),
    saveAs: () => void saveDesign(true),
    close: () => guardUnsaved(closeDesign),
    exportIso: () => void exportDesignIso(),
    burn: burnDesign,
    editing: () => !home.value,
    showForTour: () => {
      tab.value = 'edit'
      openPositionPart('contents')
    },
    discSize: () => designSize.value,
    canBurn: () => canBurn.value,
    undo,
    redo,
    canUndo: () => !home.value && undoStack.value.length > 0,
    canRedo: () => !home.value && redoStack.value.length > 0,
    duplicate: duplicateSelected,
    remove: deleteSelected,
    burnLook: () => ({ viewing: viewingOf(discImage().guidePos), picture: designPicture() }),
    hasSelection: () => !home.value && hasSelection.value,
  }
  window.addEventListener('keydown', onKeyDown)
  void setupTauriFileDrop()

  void loadRecents()
})

onBeforeUnmount(() => {
  s.holo = null
  window.removeEventListener('keydown', onKeyDown)
  unlistenQuit?.()
  clearTimeout(previewTimer)
  unlistenTauriDrop?.()
})
</script>

<style scoped>
.holo { position: relative; --side: calc(var(--oc-page-gutter) + 348px + var(--oc-space-lg)); }
/* The stage runs to the panel's edge, so the panel keeps its own gap from it. */
.side { width: var(--side); flex: none; min-height: 0; display: flex; flex-direction: column; gap: var(--oc-space-md); padding: 64px var(--oc-space-lg) var(--oc-space-lg) var(--oc-page-gutter); }
/* A scroller clips sideways too: room for the 2px focus ring of full-width fields, the content stays put. */
.fields { width: auto; max-width: none; min-height: 0; overflow-y: auto; scrollbar-gutter: stable; margin-inline: -4px; padding-inline: 4px; }
/* The height of the bar over it, for what sits below: a length, so that it can glide. */
@property --bar { syntax: '<length>'; inherits: true; initial-value: 32px; }
.stage { position: relative; flex: 1; min-width: 0; min-height: 0; overflow: hidden; transition: --bar var(--oc-duration-fold) var(--oc-ease); }
.over { position: absolute; z-index: 1; top: var(--oc-space-md); left: var(--oc-space-lg); right: var(--oc-space-md); }
/* Going, they stay where they were and leave the page to the start list. */
.side.fade-leave-active, .stage.fade-leave-active { position: absolute; inset: 0 auto 0 0; }
.stage.fade-leave-active { inset: 0 0 0 var(--side); }
.stage-body { position: absolute; inset: 0; display: grid; place-items: center; }
/* Edit and preview cross-fade, the one arriving settling in from a touch larger. */
.stage-enter-active, .stage-leave-active { transition: opacity 280ms var(--oc-ease), transform 280ms var(--oc-ease); }
.stage-enter-from { opacity: 0; transform: scale(1.02); }
.stage-leave-to { opacity: 0; transform: scale(0.98); }
@media (prefers-reduced-motion: reduce) { .stage-enter-active, .stage-leave-active { transition: none; } }
.drop-scrim { position: absolute; inset: 0; display: grid; place-content: center; justify-items: center; gap: var(--oc-space-sm); background: var(--oc-bg-glass); pointer-events: none; }
.hint { position: absolute; padding: var(--oc-space-2xs) var(--oc-space-md); border-radius: var(--oc-radius-pill); background: var(--oc-bg-glass); box-shadow: var(--oc-glass-edge); backdrop-filter: blur(18px); pointer-events: none; }
/* Over the start page, edit and preview alike; while a design opens, nothing under it is to be reached. */
.waiting { position: absolute; inset: 0; z-index: 2; display: grid; place-items: center; }
.waiting.through { pointer-events: none; }
.waiting-leave-active { pointer-events: none; transition: opacity 120ms var(--oc-ease); }
.waiting-leave-to { opacity: 0; }
.float { position: absolute; right: var(--oc-space-md); bottom: var(--oc-space-sm); pointer-events: none; }
.float.left { right: auto; left: var(--oc-space-lg); }
.gestures { display: flex; gap: var(--oc-space-md); }
/* Beside the axes in the corner. */
.float.left.edit-gestures { left: 96px; flex-wrap: wrap; max-width: calc(100% - 96px - 260px); }
.gesture { display: inline-flex; align-items: center; gap: var(--oc-space-2xs); }
</style>
