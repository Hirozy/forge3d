// Cargo sets the target OS, including when the binary is cross-compiled.
export const windows = import.meta.env.VITE_FORGE3D_PLATFORM === 'windows'

// Pairs are [English, Simplified Chinese]. Keep filenames and other user data
// in placeholders so they never take part in plural selection or translation.
export const messages = {
  // Shared controls
  cancel: ['Cancel', '取消'],
  close: ['Close', '关闭'],
  createIndex: ['Build index', '建立索引'],
  importModel: ['Import model', '导入模型'],
  editModel: ['Edit details', '编辑信息'],
  settings: ['Library settings', '模型库设置'],
  previewOnly: ['Read-only preview', '只读预览'],
  revealFile: windows
    ? ['Show in File Explorer', '在文件资源管理器中显示']
    : ['Show in Finder', '在 Finder 中显示'],
  moveToTrash: windows ? ['Move to Recycle Bin', '移到回收站'] : ['Move to Trash', '移到废纸篓'],
  trashHint: windows
    ? [
        'This working file will go to the Recycle Bin. Originals and other copies will stay unchanged.',
        '此工作文件将移到系统回收站，原始文件和其他副本不受影响。',
      ]
    : [
        'This working file will go to the Trash. Originals and other copies will stay unchanged.',
        '此工作文件将移到系统废纸篓，原始文件和其他副本不受影响。',
      ],
  openIn: ['Open in {slicer}', '用 {slicer} 打开'],
  author: ['Author', '作者'],
  category: ['Category', '分类'],
  tags: ['Tags', '标签'],
  notes: ['Notes', '备注'],
  cover: ['Cover', '封面'],
  loading: ['Loading…', '正在加载…'],
  files: ['Files', '文件'],
  modelCount: ['{count} model | {count} models', '{count} 个模型'],
  projectCount: ['{count} project | {count} projects', '{count} 个工程'],
  plateCount: ['{count} plate | {count} plates', '{count} 盘'],
  // App navigation
  home: ['Forge3D home', 'Forge3D 首页'],
  navigation: ['Main navigation', '主导航'],
  language: ['Language', '界面语言'],
  library: ['Library', '模型库'],
  favorites: ['Favorites', '我的收藏'],
  recent: ['Recent', '最近打开'],
  localLibrary: ['Local library', '本地模型库'],
  refresh: ['Refresh library', '刷新模型库'],
  refreshed: ['Library refreshed', '模型库已刷新'],
  retry: ['Retry', '重试'],
  loadingLibrary: ['Loading library…', '正在读取模型库…'],
  dismiss: ['Dismiss notification', '关闭提示'],
  // Gallery
  search: ['Search models', '搜索模型'],
  searchHint: ['Search by name, number, author or tag', '搜索模型、编号、作者或标签'],
  clearSearch: ['Clear search', '清除搜索'],
  sortDesc: ['Highest number', '编号降序'],
  sortAsc: ['Lowest number', '编号升序'],
  sortModified: ['Recently modified', '最近修改'],
  sortName: ['Name', '名称排序'],
  allModels: ['All models', '全部模型'],
  withWorking: ['With working files', '有工作文件'],
  onlyOriginal: ['Originals only', '仅有原件'],
  needsReview: ['Needs attention', '需要检查'],
  filters: ['Filters', '筛选'],
  filterOptions: ['Filter models', '筛选条件'],
  reset: ['Reset', '重置'],
  projectState: ['Project status', '工程状态'],
  allCategories: ['All categories', '全部分类'],
  showModels: ['Show {count} model | Show {count} models', '查看 {count} 个模型'],
  grid: ['Grid view', '网格视图'],
  list: ['List view', '列表视图'],
  originalCount: ['{count} original | {count} originals', '{count} 个原件'],
  workingCount: ['{count} working file | {count} working files', '{count} 个工作文件'],
  otherCount: ['{count} other project | {count} other projects', '另有 {count} 个工程'],
  favorite: ['Add to favorites', '收藏'],
  unfavorite: ['Remove from favorites', '取消收藏'],
  favoriteName: ['Add {name} to favorites', '收藏{name}'],
  unfavoriteName: ['Remove {name} from favorites', '取消收藏{name}'],
  preferredHint: ['Open the preferred file in Bambu Studio', '用 Bambu Studio 打开推荐文件'],
  openPreferred: ['Open preferred', '打开推荐'],
  noMatches: ['No matching models', '没有符合条件的模型'],
  clearAll: ['Clear search and filters', '清除搜索和筛选'],
  noFavorites: ['No favorites yet', '还没有收藏模型'],
  favoriteHint: ['Select the heart on a model to add it here.', '点一下模型封面上的爱心，就能在这里找到它。'],
  browse: ['Browse library', '浏览模型库'],
  noRecent: ['No recently opened models', '还没有打开记录'],
  recentHint: [
    'Models you open in Bambu Studio or OrcaSlicer from this browser appear here.',
    '通过这个浏览器用 Bambu Studio 或 OrcaSlicer 打开过的模型会显示在这里。',
  ],
  empty: ['Your library is empty', '模型库里还没有工程'],
  importHint: [
    'Import one or more original 3MF files from your computer.',
    '从本机导入一份或多份 3MF 原件。',
  ],
  selectFiles: ['Choose files', '选择文件'],
  // Details
  working: ['Working files', '工作文件'],
  originals: ['Original files', '原始文件'],
  addOriginals: ['Add originals', '追加原始文件'],
  originalHint: [
    'Add 3MF files for this model here. Existing files stay unchanged.',
    '可以在这里为当前模型追加 3MF 原件，已有文件会保留。',
  ],
  addBeforeFork: [
    'Add an original below, then fork it to create a working copy.',
    '先在下方追加原始文件，再用 Fork 创建工作副本。',
  ],
  other: ['Other projects', '其他工程'],
  viewCover: ['View cover', '查看封面'],
  pictureCount: ['{count} image | {count} images', '{count} 张展示图'],
  folderHint: windows
    ? ['Open the model folder in File Explorer', '在文件资源管理器中打开模型目录']
    : ['Open the model folder in Finder', '在 Finder 中打开模型目录'],
  folder: ['Open folder', '打开目录'],
  protected: ['Protected', '原件保护'],
  firstFork: [
    'Fork a project below to edit a working copy in Bambu Studio or OrcaSlicer.',
    '从下方的工程 Fork 一份工作副本，即可在 Bambu Studio 或 OrcaSlicer 中编辑。',
  ],
  previewFile: ['Preview {name}', '预览 {name}'],
  forkedFrom: ['Forked from {name}', '来自 {name}'],
  forkHint: ['Fork an independent working copy', 'Fork 为独立工作副本'],
  fileOptions: ['File details and more actions', '文件信息与更多操作'],
  attachments: ['Attachments', '附件'],
  addAssets: ['Add files', '添加附件'],
  assetHint: [
    'Add a print video, photo or reference file to this model.',
    '可以在这里添加打印视频、照片或参考文件。',
  ],
  download: ['Download', '下载'],
  downloadFile: ['Download {name}', '下载 {name}'],
  noPreview: ['No preview', '暂无预览'],
  // Status messages
  failed: ['Action failed', '操作失败'],
  moved: ['The file has moved. Select it again.', '文件已移走，请重新选择'],
  disconnected: [
    'Cannot connect to Forge3D. Check that the local service is running.',
    '无法连接 Forge3D，请检查本机服务是否正在运行。',
  ],
  interrupted: [
    'Check the connection and refresh to see if the action completed.',
    '操作未完成，请检查连接并刷新确认。',
  ],
  readOnly: [
    'Resolve the metadata errors or duplicate model numbers first.',
    '请先处理模型信息中的错误或编号冲突',
  ],
  incomplete: ['The scan was incomplete. Check the library warnings.', '扫描不完整，请检查模型库中的警告。'],
  indexed: ['Library index created', '已建立模型库索引'],
  saved: ['Saved', '已保存'],
  trashed: windows
    ? ['Moved {name} to the Recycle Bin', '已将 {name} 移到回收站']
    : ['Moved {name} to the Trash', '已将 {name} 移到废纸篓'],
  opened: ['Sent to {slicer}', '已交给 {slicer} 打开'],
  revealed: windows
    ? ['Shown in File Explorer', '已在文件资源管理器中显示']
    : ['Shown in Finder', '已在 Finder 中显示'],
} as const satisfies Record<string, readonly [string, string]>
