<template>
  <section class="article-editor-page">
    <header class="editor-header">
      <div class="header-text">
        <h1>{{ isEditing ? '编辑文章' : '新增文章' }}</h1>
        <p>Nehex Editor Ver{{ adminVersion }}</p>
      </div>
      <div class="header-actions">
        <v-btn
          prepend-icon="mdi-arrow-left"
          variant="text"
          @click="goManage"
        >
          返回管理
        </v-btn>
        <v-btn
          color="secondary"
          prepend-icon="mdi-file-document-edit-outline"
          :disabled="!canSubmit"
          :loading="submitting && activeSubmitAction === 'draft'"
          variant="tonal"
          @click="submitDraft"
        >
          保存草稿
        </v-btn>
        <v-btn
          color="primary"
          prepend-icon="mdi-publish"
          :disabled="!canSubmit"
          :loading="submitting && activeSubmitAction === 'publish'"
          @click="submitPublish"
        >
          {{ isEditing ? '发布并返回' : '发布文章' }}
        </v-btn>
      </div>
    </header>

    <v-progress-linear
      v-if="loading"
      class="mb-4"
      color="primary"
      indeterminate
    />

    <div class="workspace-grid">
      <section
        class="editor-card"
        @dragenter.prevent="onDragEnter"
        @dragover.prevent="onDragOver"
        @dragleave.prevent="onDragLeave"
        @drop.prevent="onDropImage"
      >
        <header class="editor-card-head">
          <div class="editor-title-wrap">
            <span class="editor-card-title">Markdown</span>
            <span class="editor-card-subtitle"></span>
          </div>

          <div class="editor-toolbar">
            <v-btn
              density="comfortable"
              size="small"
              variant="text"
              prepend-icon="mdi-format-header-1"
              @click="insertHeading(1)"
            >
              H1
            </v-btn>
            <v-btn
              density="comfortable"
              size="small"
              variant="text"
              prepend-icon="mdi-format-header-2"
              @click="insertHeading(2)"
            >
              H2
            </v-btn>
            <v-btn
              density="comfortable"
              size="small"
              variant="text"
              prepend-icon="mdi-format-header-3"
              @click="insertHeading(3)"
            >
              H3
            </v-btn>
            <v-btn
              density="comfortable"
              size="small"
              variant="text"
              prepend-icon="mdi-format-bold"
              @click="insertBold"
            >
              粗体
            </v-btn>
            <v-btn
              density="comfortable"
              size="small"
              variant="text"
              prepend-icon="mdi-format-italic"
              @click="insertItalic"
            >
              斜体
            </v-btn>
            <v-btn
              density="comfortable"
              size="small"
              variant="text"
              prepend-icon="mdi-format-list-bulleted"
              @click="insertBulletList"
            >
              列表
            </v-btn>
            <v-btn
              density="comfortable"
              size="small"
              variant="text"
              prepend-icon="mdi-format-list-numbered"
              @click="insertOrderedList"
            >
              有序
            </v-btn>
            <v-btn
              density="comfortable"
              size="small"
              variant="text"
              prepend-icon="mdi-format-quote-open"
              @click="insertQuote"
            >
              引用
            </v-btn>
            <v-btn
              density="comfortable"
              size="small"
              variant="text"
              prepend-icon="mdi-format-strikethrough-variant"
              @click="insertStrikethrough"
            >
              删除线
            </v-btn>
            <v-btn
              density="comfortable"
              size="small"
              variant="text"
              prepend-icon="mdi-link-variant"
              @click="insertLink"
            >
              链接
            </v-btn>
            <v-btn
              density="comfortable"
              size="small"
              variant="text"
              prepend-icon="mdi-code-tags"
              @click="insertCodeBlock"
            >
              代码块
            </v-btn>
            <v-btn
              density="comfortable"
              size="small"
              variant="text"
              prepend-icon="mdi-table"
              @click="insertTable"
            >
              表格
            </v-btn>
            <v-btn
              density="comfortable"
              size="small"
              variant="text"
              prepend-icon="mdi-minus"
              @click="insertHorizontalRule"
            >
              分割线
            </v-btn>
            <div class="editor-media-actions">
              <ImageUploadHintCard
                class="editor-upload-card editor-upload-card--picker"
                :disabled="uploadingImage"
                icon="mdi-folder-image"
                mode="action"
                title="从媒体库选择"
                hint="选择媒体库内已上传图片"
                @activate="openMediaLibraryPicker"
              />
              <ImageUploadHintCard
                class="editor-upload-card"
                :loading="uploadingImage"
                title="上传并插入图片"
                hint="拖动到卡片或点击选择图片"
                @select-files="handleUploadCardFiles"
              />
            </div>
          </div>
        </header>

        <div class="editor-surface">
          <textarea
            v-if="!previewMode"
            ref="markdownInputRef"
            v-model="editorForm.content"
            @paste="onPasteImage"
            class="markdown-input"
            placeholder="在这里输入 Markdown 内容..."
            spellcheck="false"
          />
          <article
            v-else
            class="markdown-preview"
            v-html="renderedMarkdown"
          />

          <div v-if="dragOver" class="drop-overlay">松开鼠标上传图片并插入 Markdown</div>

          <v-btn
            class="preview-toggle"
            color="primary"
            size="small"
            variant="elevated"
            :prepend-icon="previewMode ? 'mdi-pencil' : 'mdi-eye-outline'"
            @click="togglePreviewMode"
          >
            {{ previewMode ? '返回编辑' : '预览' }}
          </v-btn>
        </div>
      </section>

      <aside class="settings-card">
        <header class="settings-head">
          <h2>文章设置</h2>
        </header>

        <div class="settings-form">
          <v-text-field
            v-model="editorForm.title"
            label="文章标题"
            variant="outlined"
          />

          <v-select
            v-model="editorForm.className"
            :items="classOptions"
            item-title="label"
            item-value="value"
            label="文章分类"
            no-data-text="暂无可用分类"
            variant="outlined"
          />

          <v-text-field
            v-model="editorForm.tag"
            label="标签（可选）"
            variant="outlined"
          />

          <v-text-field
            v-model="editorForm.articleTopImage"
            label="封面图片链接（可选）"
            variant="outlined"
          />

          <v-text-field
            v-model.number="editorForm.top"
            label="置顶权重（top）"
            min="0"
            type="number"
            variant="outlined"
          />

          <v-text-field
            v-model.number="editorForm.read"
            label="阅读数（read）"
            min="0"
            type="number"
            variant="outlined"
          />

          <v-select
            v-model.number="editorForm.status"
            :items="statusOptions"
            item-title="label"
            item-value="value"
            label="发布状态（status）"
            variant="outlined"
          />

          <v-textarea
            v-model="editorForm.aiSummary"
            auto-grow
            label="AI总结（aiSummary）"
            min-rows="3"
            rows="4"
            variant="outlined"
          />

          <v-btn
            color="primary"
            prepend-icon="mdi-creation-outline"
            :loading="generatingAiSummary"
            :disabled="!editorForm.content.trim()"
            variant="tonal"
            @click="generateAiSummaryText"
          >
            生成AI总结
          </v-btn>
        </div>
      </aside>
    </div>
    <MediaLibraryImagePicker
      v-model="mediaPickerVisible"
      @select-image="handleMediaLibrarySelect"
    />
    <UnsavedChangesLeaveDialog
      v-model="unsavedLeaveDialogVisible"
      @cancel="cancelUnsavedLeave"
      @confirm="confirmUnsavedLeave"
    />
  </section>
</template>

<script lang="ts" setup>
import MarkdownIt from 'markdown-it'
import { computed, nextTick, onMounted, reactive, ref, shallowRef } from 'vue'
import { useRouter } from 'vue-router'
import {
  createArticle,
  fetchArticleById,
  updateArticle,
  type ArticleItem,
  type ArticleUpsertPayload,
} from '@/services/articles'
import { useGlobalSnackbar } from '@/composables/useGlobalSnackbar'
import { fetchArticleClassOptions, type ArticleClassOption } from '@/services/settings'
import { uploadMarkdownImage } from '@/services/storage'
import { generateArticleSummary } from '@/services/ai'
import ImageUploadHintCard from '@/components/admin/ImageUploadHintCard.vue'
import MediaLibraryImagePicker from '@/components/admin/MediaLibraryImagePicker.vue'
import UnsavedChangesLeaveDialog from '@/components/common/UnsavedChangesLeaveDialog.vue'
import { useUnsavedChangesGuard } from '@/composables/useUnsavedChangesGuard'

const props = defineProps<{
  articleId?: number | null
}>()

const adminVersion = __NEHEX_ADMIN_VERSION__
const router = useRouter()
const markdown = new MarkdownIt({
  html: false,
  linkify: true,
  breaks: true,
  typographer: true,
})

type EditorForm = {
  title: string
  className: string
  tag: string
  articleTopImage: string
  aiSummary: string
  top: number
  read: number
  status: number
  content: string
}

type SelectionTransformResult = {
  text: string
  selectionStart?: number
  selectionEnd?: number
}

type SelectedMediaImage = {
  url: string
  fileName: string
}

type EditorSnapshot = {
  title: string
  className: string
  tag: string
  articleTopImage: string
  aiSummary: string
  top: number
  read: number
  status: 0 | 1
  content: string
}

const DEFAULT_CLASS_OPTIONS: ArticleClassOption[] = [
  {
    value: 'default',
    label: '默认分类',
  },
]
const statusOptions = [
  { label: '草稿（0）', value: 0 },
  { label: '已发布（1）', value: 1 },
]

const loading = ref(false)
const submitting = ref(false)
const activeSubmitAction = ref<'draft' | 'publish' | null>(null)
const uploadingImage = ref(false)
const generatingAiSummary = ref(false)
const mediaPickerVisible = ref(false)
const errorMessage = ref('')
const successMessage = ref('')
const previewMode = ref(false)
const dragOver = ref(false)
const dragDepth = ref(0)
const markdownInputRef = ref<HTMLTextAreaElement | null>(null)
const savedSnapshot = ref('')
const savedArticle = shallowRef<ArticleItem | null>(null)

const classOptions = ref<ArticleClassOption[]>(DEFAULT_CLASS_OPTIONS)
const {
  showGlobalSuccess,
  showGlobalError,
  showGlobalProgress,
  updateGlobalProgress,
  hideGlobalSnackbar,
} = useGlobalSnackbar()

const editorForm = reactive<EditorForm>({
  title: '',
  className: 'default',
  tag: '',
  articleTopImage: '',
  aiSummary: '',
  top: 0,
  read: 0,
  status: 1,
  content: '',
})

const isEditing = computed(() => Number.isFinite(props.articleId))
const canSubmit = computed(() => !loading.value && !submitting.value
  && (props.articleId === undefined || savedArticle.value?.id === props.articleId))

const renderedMarkdown = computed(() => {
  const content = editorForm.content.trim()
  if (!content) {
    return '<p class="preview-empty">暂无内容，输入 Markdown 后点击右下角预览。</p>'
  }
  return markdown.render(content)
})

function _buildEditorSnapshot(): EditorSnapshot {
  return {
    title: editorForm.title.trim(),
    className: editorForm.className.trim(),
    tag: editorForm.tag.trim(),
    articleTopImage: editorForm.articleTopImage.trim(),
    aiSummary: editorForm.aiSummary.trim(),
    top: normalizeNumber(editorForm.top),
    read: normalizeNumber(editorForm.read),
    status: normalizeStatus(editorForm.status),
    content: editorForm.content,
  }
}

function _serializeSnapshot(snapshot: EditorSnapshot): string {
  return JSON.stringify(snapshot)
}

function syncSavedSnapshot(): void {
  savedSnapshot.value = _serializeSnapshot(_buildEditorSnapshot())
}

const hasUnsavedChanges = computed(() => _serializeSnapshot(_buildEditorSnapshot()) !== savedSnapshot.value)
const {
  unsavedLeaveDialogVisible,
  confirmUnsavedLeave,
  cancelUnsavedLeave,
} = useUnsavedChangesGuard(hasUnsavedChanges)

function ensureClassOption(value: string): void {
  const normalized = value.trim()
  if (!normalized) {
    return
  }

  const exists = classOptions.value.some((item) => item.value === normalized)
  if (!exists) {
    classOptions.value = [
      ...classOptions.value,
      {
        value: normalized,
        label: normalized,
      },
    ]
  }
}

function normalizeNumber(value: number): number {
  if (!Number.isFinite(value)) {
    return 0
  }
  return Math.max(0, Math.floor(value))
}

function normalizeStatus(value: number): 0 | 1 {
  return Number(value) > 0 ? 1 : 0
}

function _escapeMarkdownText(value: string): string {
  return value.replace(/[\[\]\(\)]/g, '')
}

function _pickFirstImage(files: FileList | null): File | null {
  if (!files || files.length <= 0) {
    return null
  }

  for (const file of Array.from(files)) {
    if (file.type.startsWith('image/')) {
      return file
    }
  }

  return null
}

function _pickClipboardImage(event: ClipboardEvent): File | null {
  const items = event.clipboardData?.items
  if (!items) {
    return null
  }
  for (const item of Array.from(items)) {
    if (item.kind !== 'file' || !item.type.startsWith('image/')) {
      continue
    }
    return item.getAsFile()
  }
  return null
}

function ensureEditMode(callback: () => void): void {
  if (!previewMode.value) {
    callback()
    return
  }

  previewMode.value = false
  nextTick(() => {
    callback()
  })
}

function updateSelection(transform: (selectedText: string) => SelectionTransformResult): void {
  const content = editorForm.content
  const input = markdownInputRef.value

  const start = input?.selectionStart ?? content.length
  const end = input?.selectionEnd ?? start
  const selectedText = content.slice(start, end)
  const result = transform(selectedText)

  editorForm.content = `${content.slice(0, start)}${result.text}${content.slice(end)}`

  requestAnimationFrame(() => {
    const latestInput = markdownInputRef.value
    if (!latestInput) {
      return
    }

    latestInput.focus()
    const selectionStart = start + (result.selectionStart ?? result.text.length)
    const selectionEnd = start + (result.selectionEnd ?? selectionStart - start)
    latestInput.setSelectionRange(selectionStart, selectionEnd)
  })
}

function wrapSelection(before: string, after: string, placeholder: string): void {
  ensureEditMode(() => {
    updateSelection((selectedText) => {
      if (selectedText) {
        const text = `${before}${selectedText}${after}`
        return { text }
      }

      const text = `${before}${placeholder}${after}`
      return {
        text,
        selectionStart: before.length,
        selectionEnd: before.length + placeholder.length,
      }
    })
  })
}

function prefixSelectionLines(prefix: string, placeholder: string): void {
  ensureEditMode(() => {
    updateSelection((selectedText) => {
      if (!selectedText) {
        const text = `${prefix}${placeholder}`
        return {
          text,
          selectionStart: prefix.length,
          selectionEnd: prefix.length + placeholder.length,
        }
      }

      const text = selectedText
        .split('\n')
        .map((line) => `${prefix}${line}`)
        .join('\n')

      return { text }
    })
  })
}

function insertHeading(level: 1 | 2 | 3): void {
  const prefix = `${'#'.repeat(level)} `
  const placeholder = level === 1
    ? '一级标题'
    : level === 2
      ? '二级标题'
      : '三级标题'
  prefixSelectionLines(prefix, placeholder)
}

function insertBold(): void {
  wrapSelection('**', '**', '粗体文本')
}

function insertItalic(): void {
  wrapSelection('*', '*', '斜体文本')
}

function insertQuote(): void {
  prefixSelectionLines('> ', '引用内容')
}

function insertBulletList(): void {
  prefixSelectionLines('- ', '列表项')
}

function insertOrderedList(): void {
  prefixSelectionLines('1. ', '列表项')
}

function insertLink(): void {
  ensureEditMode(() => {
    updateSelection((selectedText) => {
      const linkText = selectedText || '链接文字'
      const text = `[${linkText}](https://example.com)`
      const urlStart = text.indexOf('https://example.com')
      return {
        text,
        selectionStart: urlStart,
        selectionEnd: urlStart + 'https://example.com'.length,
      }
    })
  })
}

function insertCodeBlock(): void {
  ensureEditMode(() => {
    updateSelection((selectedText) => {
      const codeText = selectedText || 'code'
      const text = `\n\`\`\`\n${codeText}\n\`\`\`\n`
      const selectionStart = 5
      return {
        text,
        selectionStart,
        selectionEnd: selectionStart + codeText.length,
      }
    })
  })
}

function insertStrikethrough(): void {
  wrapSelection('~~', '~~', '删除线文本')
}

function insertHorizontalRule(): void {
  ensureEditMode(() => {
    updateSelection(() => ({
      text: '\n---\n',
      selectionStart: 5,
      selectionEnd: 5,
    }))
  })
}

function insertTable(): void {
  ensureEditMode(() => {
    updateSelection(() => {
      const text = '\n| 列1 | 列2 |\n| --- | --- |\n| 内容1 | 内容2 |\n'
      const focusStart = text.indexOf('内容1')
      return {
        text,
        selectionStart: focusStart,
        selectionEnd: focusStart + '内容1'.length,
      }
    })
  })
}

function togglePreviewMode(): void {
  previewMode.value = !previewMode.value
}

function _insertMarkdownImage(url: string, fileName: string): void {
  const altText = _escapeMarkdownText(fileName.replace(/\.[^.]+$/, '').trim()) || 'image'
  const snippet = `\n![${altText}](${url})\n`

  ensureEditMode(() => {
    updateSelection(() => ({ text: snippet }))
  })
}

async function _uploadImageAndInsert(file: File): Promise<void> {
  if (uploadingImage.value) {
    return
  }

  uploadingImage.value = true
  errorMessage.value = ''

  try {
    showGlobalProgress('图片上传中 0%', 0)

    const imageUrl = await uploadMarkdownImage(file, {
      onProgress: ({ percent }) => {
        updateGlobalProgress(`图片上传中 ${percent}%`, percent)
      },
    })
    _insertMarkdownImage(imageUrl, file.name)
    showGlobalSuccess('图片上传成功')
  } catch (error) {
    hideGlobalSnackbar()
    const message = error instanceof Error ? error.message : '图片上传失败'
    errorMessage.value = message
    showGlobalError(message)
  } finally {
    uploadingImage.value = false
  }
}

async function handleUploadCardFiles(files: File[]): Promise<void> {
  const imageFile = files[0] || null
  if (!imageFile) {
    return
  }
  await _uploadImageAndInsert(imageFile)
}

function openMediaLibraryPicker(): void {
  if (uploadingImage.value) {
    return
  }
  mediaPickerVisible.value = true
}

function handleMediaLibrarySelect(payload: SelectedMediaImage): void {
  const imageUrl = payload.url.trim()
  if (!imageUrl) {
    return
  }
  const fileName = payload.fileName.trim() || 'image'
  _insertMarkdownImage(imageUrl, fileName)
}

function onDragEnter(): void {
  dragDepth.value += 1
  dragOver.value = true
}

function onDragOver(event: DragEvent): void {
  const imageFile = _pickFirstImage(event.dataTransfer?.files || null)
  if (imageFile) {
    event.dataTransfer!.dropEffect = 'copy'
    dragOver.value = true
  }
}

function onDragLeave(): void {
  dragDepth.value = Math.max(0, dragDepth.value - 1)
  if (dragDepth.value === 0) {
    dragOver.value = false
  }
}

async function onDropImage(event: DragEvent): Promise<void> {
  dragDepth.value = 0
  dragOver.value = false
  const imageFile = _pickFirstImage(event.dataTransfer?.files || null)
  if (!imageFile) {
    return
  }
  await _uploadImageAndInsert(imageFile)
}

async function onPasteImage(event: ClipboardEvent): Promise<void> {
  const imageFile = _pickClipboardImage(event)
  if (!imageFile) {
    return
  }
  event.preventDefault()
  await _uploadImageAndInsert(imageFile)
}

function buildPayload(statusOverride?: 0 | 1): ArticleUpsertPayload | null {
  const status = normalizeStatus(statusOverride ?? editorForm.status)
  let title = editorForm.title.trim()
  const className = editorForm.className.trim()

  if (!title) {
    if (status === 0) {
      title = '未命名草稿'
    } else {
      errorMessage.value = '文章标题不能为空'
      showGlobalError('文章标题不能为空')
      return null
    }
  }

  if (!className) {
    errorMessage.value = '文章分类不能为空'
    showGlobalError('文章分类不能为空')
    return null
  }

  return {
    title,
    class: className,
    tag: editorForm.tag.trim() || null,
    articleTopImage: editorForm.articleTopImage.trim() || null,
    aiSummary: editorForm.aiSummary.trim() || null,
    top: normalizeNumber(editorForm.top),
    read: normalizeNumber(editorForm.read),
    status,
    content: editorForm.content.trim() || null,
  }
}

function fillEditorForm(article: ArticleItem): void {
  if (!article?.version?.trim() || !Number.isSafeInteger(article.read)
    || (isEditing.value && article.id !== props.articleId)) {
    throw new Error('文章详情数据不完整，请重新加载')
  }
  editorForm.title = article.title?.trim() || ''
  const className = article.class?.trim() || classOptions.value[0]?.value || 'default'
  ensureClassOption(className)
  editorForm.className = className
  editorForm.tag = article.tag?.trim() || ''
  editorForm.articleTopImage = article.articleTopImage?.trim() || ''
  editorForm.aiSummary = article.aiSummary?.trim() || ''
  editorForm.top = Number.isFinite(article.top) ? Number(article.top) : 0
  editorForm.read = article.read
  const rawStatus = Number(article.status)
  editorForm.status = Number.isFinite(rawStatus) ? normalizeStatus(rawStatus) : 1
  editorForm.content = article.content || ''
  savedArticle.value = article
}

async function generateAiSummaryText(): Promise<void> {
  const content = editorForm.content.trim()
  if (!content) {
    showGlobalError('请先填写文章内容后再生成 AI 总结')
    return
  }
  if (generatingAiSummary.value) {
    return
  }

  generatingAiSummary.value = true
  try {
    const summary = await generateArticleSummary(content)
    editorForm.aiSummary = summary
    showGlobalSuccess('AI 总结已生成')
  } catch (error) {
    const message = error instanceof Error ? error.message : 'AI 总结生成失败'
    showGlobalError(message)
  } finally {
    generatingAiSummary.value = false
  }
}

async function loadClassOptions(): Promise<void> {
  try {
    const options = await fetchArticleClassOptions()
    classOptions.value = options.length > 0 ? options : DEFAULT_CLASS_OPTIONS
  } catch {
    classOptions.value = DEFAULT_CLASS_OPTIONS
  }

  if (!classOptions.value.some((item) => item.value === editorForm.className)) {
    editorForm.className = classOptions.value[0]?.value || 'default'
  }
}

async function loadArticleDetail(): Promise<void> {
  if (!isEditing.value || !props.articleId) {
    return
  }

  loading.value = true
  errorMessage.value = ''
  try {
    const article = await fetchArticleById(props.articleId)
    fillEditorForm(article)
  } catch (error) {
    const message = error instanceof Error ? error.message : '加载文章详情失败'
    errorMessage.value = message
    showGlobalError(message)
  } finally {
    loading.value = false
  }
}

async function submitEditor(
  nextStatus?: 0 | 1,
  stayOnPage = false,
  action: 'draft' | 'publish' = 'publish',
): Promise<void> {
  if (!canSubmit.value) return
  successMessage.value = ''
  errorMessage.value = ''

  const payload = buildPayload(nextStatus)
  if (!payload) {
    return
  }

  activeSubmitAction.value = action
  submitting.value = true

  try {
    const saved = savedArticle.value
      ? await updateArticle(savedArticle.value, payload)
      : await createArticle(payload)

    fillEditorForm(saved)
    syncSavedSnapshot()

    const savedAsDraft = normalizeStatus(payload.status) === 0
    if (isEditing.value && props.articleId) {
      showGlobalSuccess(savedAsDraft ? '草稿已保存' : '文章已发布')
      if (!stayOnPage) {
        await router.push('/articles')
      }
      return
    }

    if (savedAsDraft && stayOnPage) {
      showGlobalSuccess('草稿已创建')
      await router.replace(`/articles/edit/${saved.id}`)
      return
    }

    showGlobalSuccess(savedAsDraft ? '草稿已保存' : '文章发布成功')
    if (!stayOnPage) {
      await router.push('/articles')
    }
  } catch (error) {
    const message = error instanceof Error ? error.message : '保存文章失败'
    errorMessage.value = message
    showGlobalError(message)
  } finally {
    activeSubmitAction.value = null
    submitting.value = false
  }
}

async function submitDraft(): Promise<void> {
  await submitEditor(0, true, 'draft')
}

async function submitPublish(): Promise<void> {
  await submitEditor(1, false, 'publish')
}

async function goManage(): Promise<void> {
  await router.push('/articles')
}

onMounted(async () => {
  await loadClassOptions()
  await loadArticleDetail()
  syncSavedSnapshot()
})
</script>

<style scoped>
.article-editor-page {
  display: flex;
  flex-direction: column;
  gap: 14px;
  height: calc(100vh - 64px);
  min-height: 0;
  overflow: hidden;
}

.editor-header {
  display: flex;
  justify-content: space-between;
  align-items: flex-end;
  gap: 12px;
}

.header-text h1 {
  margin: 0;
  font-size: 28px;
  color: var(--admin-text-heading);
}

.header-text p {
  margin: 6px 0 0;
  color: var(--admin-text-muted);
}

.header-actions {
  display: flex;
  gap: 10px;
  flex-shrink: 0;
}

.workspace-grid {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 320px;
  gap: 14px;
  align-items: stretch;
  flex: 1;
  min-height: 0;
}

.editor-card,
.settings-card {
  border: 1px solid var(--admin-border);
  border-radius: 16px;
  background: var(--admin-surface);
  min-height: 0;
}

.editor-card {
  height: 100%;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}

.editor-card-head {
  padding: 12px;
  display: flex;
  flex-direction: column;
  gap: 10px;
  border-bottom: 1px solid var(--admin-border-soft);
  background: var(--admin-card-bg-soft);
}

.editor-title-wrap {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 8px;
}

.editor-card-title {
  font-size: 14px;
  font-weight: 700;
  color: var(--admin-text-secondary);
}

.editor-card-subtitle {
  font-size: 12px;
  color: var(--admin-text-faint);
}

.editor-toolbar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
}

.editor-media-actions {
  margin-left: auto;
  display: flex;
  flex-wrap: nowrap;
  align-items: center;
  justify-content: flex-end;
  gap: 8px;
}

.editor-upload-card {
  width: 220px;
}

.editor-upload-card--picker {
  width: 220px;
}

.editor-surface {
  position: relative;
  flex: 1;
  min-height: 0;
}

.markdown-input,
.markdown-preview {
  width: 100%;
  height: 100%;
  min-height: 0;
  border: 0;
  outline: none;
}

.markdown-input {
  resize: none;
  background: var(--admin-surface-2);
  color: var(--admin-text-primary);
  font-size: 14px;
  line-height: 1.7;
  padding: 14px;
  font-family: 'Cascadia Code', 'Consolas', 'Monaco', monospace;
}

.markdown-preview {
  overflow: auto;
  padding: 16px;
  color: var(--admin-text-secondary);
  line-height: 1.75;
}

.preview-toggle {
  position: absolute;
  right: 12px;
  bottom: 12px;
  z-index: 3;
}

.drop-overlay {
  position: absolute;
  inset: 10px;
  display: grid;
  place-items: center;
  border: 2px dashed var(--admin-accent-border-strong);
  border-radius: 12px;
  background: var(--admin-overlay-panel);
  color: var(--admin-accent-text);
  font-size: 14px;
  font-weight: 600;
  pointer-events: none;
  z-index: 2;
}

.settings-card {
  padding: 14px;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}

.settings-head h2 {
  margin: 0;
  font-size: 18px;
  color: var(--admin-accent-text);
}

.settings-head p {
  margin: 6px 0 0;
  color: var(--admin-text-faint);
  font-size: 13px;
}

.settings-form {
  margin-top: 12px;
  display: grid;
  grid-template-columns: 1fr;
  gap: 8px;
  min-height: 0;
  overflow: auto;
  padding-top: 6px;
  padding-right: 2px;
}

:deep(.markdown-preview p) {
  margin: 0 0 10px;
}

:deep(.markdown-preview h1),
:deep(.markdown-preview h2),
:deep(.markdown-preview h3),
:deep(.markdown-preview h4) {
  color: var(--admin-text-heading);
  margin: 18px 0 10px;
  line-height: 1.35;
}

:deep(.markdown-preview a) {
  color: var(--admin-link);
}

:deep(.markdown-preview code) {
  padding: 1px 5px;
  border-radius: 6px;
  background: var(--admin-border-soft);
  font-size: 13px;
}

:deep(.markdown-preview pre) {
  overflow: auto;
  padding: 10px;
  border-radius: 10px;
  background: var(--admin-overlay-mask);
}

:deep(.markdown-preview pre code) {
  padding: 0;
  background: transparent;
}

:deep(.markdown-preview blockquote) {
  margin: 12px 0;
  padding: 8px 12px;
  border-left: 3px solid var(--admin-accent-border-strong);
  background: var(--admin-accent-bg-soft);
}

:deep(.markdown-preview ul),
:deep(.markdown-preview ol) {
  padding-left: 20px;
}

:deep(.preview-empty) {
  color: var(--admin-text-faint);
}

@media (max-width: 1100px) {
  .workspace-grid {
    grid-template-columns: minmax(0, 1fr) 280px;
  }

  .editor-title-wrap {
    flex-direction: column;
    align-items: flex-start;
  }
}

@media (max-width: 900px) {
  .article-editor-page {
    height: auto;
    min-height: auto;
    overflow: visible;
  }

  .editor-header {
    flex-direction: column;
    align-items: stretch;
  }

  .header-actions {
    width: 100%;
  }

  .header-actions :deep(.v-btn) {
    flex: 1;
  }

  .workspace-grid {
    grid-template-columns: 1fr;
  }

  .editor-card {
    height: auto;
  }

  .markdown-input,
  .markdown-preview {
    min-height: 360px;
  }
}
</style>
