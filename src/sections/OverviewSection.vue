<script setup>
import {BookOpen, ChevronRight, Layers, PenLine, Upload, Users} from '@lucide/vue'

const emit = defineEmits(['navigate'])

const steps = [
  {
    num: 1,
    icon: Users,
    title: '학생 등록',
    desc: '학년 · 반 · 번호 · 이름을 등록합니다. 엑셀 파일로 명렬표를 일괄 불러올 수 있습니다.',
    section: 'student',
    hue: 'hue-student',
  },
  {
    num: 2,
    icon: Layers,
    title: '영역(Area) 구성',
    desc: '자율활동 · 진로활동 · 동아리활동 등 생기부 영역을 먼저 만들고 바이트 제한을 설정합니다.',
    section: 'area',
    hue: 'hue-area',
  },
  {
    num: 3,
    icon: BookOpen,
    title: '활동(Activity) 생성',
    desc: '생기부 각 영역 안에 들어갈 세부 활동을 만들고 해당 영역과 연결합니다.',
    section: 'activity',
    hue: 'hue-activity',
  },
  {
    num: 4,
    icon: PenLine,
    title: '생기부 작성',
    desc: '학생별 · 활동별 생기부 문장을 셀 단위로 입력합니다. 바이트 제한을 자동으로 표시합니다.',
    section: 'record',
    hue: 'hue-record',
  },
  {
    num: 5,
    icon: Upload,
    title: '엑셀로 내보내기',
    desc: '완성된 생기부 문장을 엑셀 파일로 저장합니다.',
    section: 'export',
    hue: 'hue-neutral',
  },
]

const exampleActivities = [
  {name: '전공탐색 퀴즈 대회', desc: '학생 주도 참여'},
  {name: '진로 상담 프로그램', desc: '개별 상담 참여'},
  {name: '직업인 특강 청취', desc: '외부 강사 연계'},
]

const aiActivities = [
  {name: '머신러닝 실습', desc: '모델 학습 및 결과 분석'},
  {name: 'AI 윤리 토론', desc: '사회적 영향 탐구 활동'},
  {name: '프로젝트 발표', desc: '팀 기반 문제 해결 발표'},
]

const homeroomAreas = [
  {name: '자율활동', activities: ['체육대회', '현장체험학습', '학급자치 활동', '1학기 독서 토론의 날']},
  {name: '동아리활동', activities: ['○○ 동아리 활동 내용', '자율동아리 참여', '동아리 발표회']},
  {name: '진로활동', activities: ['진로상담 프로그램', '직업인 특강', '전공탐색 캠프']},
]

const subjectExamples = [
  {
    name: '수학 세부능력 및 특기사항',
    short: '수학 세특 영역',
    activities: [
      {name: '수행평가 1', desc: '탐구 보고서 작성'},
      {name: '수행평가 2', desc: '수학 프로젝트 발표'},
      {name: '수업 태도 및 참여도', desc: '모둠 토론 · 질문 참여'},
    ],
  },
  {
    name: '인공지능기초 세부능력 및 특기사항',
    short: '인공지능기초 세특 영역',
    activities: [
      {name: '수행평가 1', desc: '인공지능의 사회적 영향력 논술하기'},
      {name: '수행평가 2', desc: '기계학습 프로젝트'},
      {name: '수업 태도 및 참여도', desc: '실습 협업 · 윤리 쟁점 토의'},
    ],
  },
]
</script>

<template>
  <div class="flex flex-col h-full overflow-hidden box-border">
    <div class="page-body flex flex-col gap-8">

      <!-- 히어로 -->
      <div class="flex flex-col gap-3">
        <div class="text-base font-medium text-ink-4">All-in-One 학교생활기록부 에디터</div>
        <h1 class="text-3xl font-semibold text-ink m-0 leading-tight">5단계로 완성하는<br>체계적인 생기부 작성</h1>
        <p class="text-base text-ink-3 m-0 leading-relaxed">
          학생 명렬표 등록부터 영역 구성, 활동 생성, 생기부 작성, 내보내기까지<br>
          아래 순서대로 진행하면 학생별 학교생활기록부 문장을 손쉽게 완성할 수 있습니다.
        </p>
      </div>

      <!-- 워크플로 스텝: 단계마다 해당 영역의 도메인 색조(.hue-*)를 옅게 쓴다 -->
      <div class="grid grid-cols-1 lg:grid-cols-2 gap-4 break-keep">
        <div
            v-for="step in steps"
            :key="step.num"
            :class="['card hue-card relative flex flex-col items-stretch gap-3', step.hue, step.hue !== 'hue-neutral' && 'hue-card--tinted', step.num === 5 && 'lg:col-span-2 border-line-2']"
        >
          <div class="flex items-center gap-3">
            <span class="hue-num text-base tabular-nums">{{ step.num }}</span>
            <component :is="step.icon" :size="22" class="hue-text shrink-0" aria-hidden="true"/>
            <h3 class="text-lg font-semibold text-ink flex-1 m-0">
              <button
                  type="button"
                  class="text-left cursor-pointer bg-transparent border-0 p-0 after:absolute after:inset-0 after:rounded-card after:content-[''] focus-visible:outline-none focus-visible:after:outline-2 focus-visible:after:outline-blue focus-visible:after:outline-offset-2"
                  @click="emit('navigate', step.section)"
              >{{ step.title }}</button>
            </h3>
          </div>
          <div class="text-base text-ink-3 leading-relaxed flex-1">{{ step.desc }}</div>
          <button
              type="button"
              tabindex="-1"
              aria-hidden="true"
              :class="['relative z-10 self-start mt-1 btn-secondary hue-chip hue-chip--follow', step.hue === 'hue-neutral' && 'hue-blue']"
              @click="emit('navigate', step.section)"
          >
            이동하기
            <ChevronRight :size="16"/>
          </button>
        </div>
      </div>

      <!-- 구조 설명 -->
      <div class="flex flex-col gap-4">
        <div class="flex flex-col gap-2">
          <h2 class="text-xl font-semibold text-ink m-0">이 프로그램은 어떻게 작동하나요?</h2>
          <p class="text-base text-ink-3 leading-relaxed m-0">
            생기부의 각 항목을 <strong class="text-ink-2 font-semibold">영역(Area)</strong>이라고 부릅니다.
            예를 들어 <strong class="text-ink-2 font-semibold">진로활동</strong>은 하나의 영역입니다.<br>
            그 안에 학생이 실제로 참여한 개별 활동들, 즉 <strong class="text-ink-2 font-semibold">활동(Activity)</strong> 여러 개를 담아 하나의 영역을 완성합니다.
          </p>
        </div>

        <!-- Area 박스 다이어그램: 두 예시를 나란히 둔다. 단 수는 화면이 아니라 이 자리의 폭으로 정한다(컨테이너 쿼리). -->
        <div class="@container">
        <div class="grid grid-cols-1 @3xl:grid-cols-2 gap-4 break-keep">
        <div v-for="ex in [{ name: '진로활동', acts: exampleActivities }, { name: '인공지능기초', acts: aiActivities }]"
             :key="ex.name"
             class="@container card flex flex-col gap-4">
          <!-- 배지가 제목 줄 가운데에 놓여 위로 2px 내려앉는다 — 당겨 카드 여백(p-6)과 맞춘다(실측) -->
          <div class="flex items-center gap-3 -mt-0.5">
            <!-- badge: Area 섹션 라벨 --><span class="badge hue-area hue-chip">Area</span>
            <span class="text-lg font-semibold text-ink">{{ ex.name }}</span>
            <!-- badge: byte 제한 라벨 --><span class="badge ml-auto tabular-nums">최대 1,500 byte</span>
          </div>

          <div class="text-base text-ink-4 pb-3 border-b border-line break-keep">
            아래 활동(Activity)들의 기록이 하나로 합쳐져 <strong class="text-ink-2 font-semibold">{{ ex.name }}</strong> 영역(Area)을 구성합니다.
          </div>

          <!-- 활동 칸: 카드 안쪽 폭이 넉넉하면 2열(카드 자신이 컨테이너다) -->
          <div class="grid gap-3 grid-cols-1 @sm:grid-cols-2">
            <div
                v-for="act in ex.acts"
                :key="act.name"
                class="flex items-center gap-3 px-4 py-3 bg-base border border-line rounded-btn"
            >
              <div class="w-2 h-2 rounded-full bg-ink-5 shrink-0"/>
              <div class="min-w-0">
                <div class="text-base font-semibold text-ink-2 whitespace-nowrap overflow-hidden text-ellipsis">{{ act.name }}</div>
                <div class="text-base text-ink-5 mt-0.5">{{ act.desc }}</div>
              </div>
            </div>

            <!-- 추가 가능 암시 카드 -->
            <div class="flex items-center gap-3 px-4 py-3 bg-transparent border border-dashed border-line-2 rounded-btn">
              <div class="w-2 text-center text-base text-ink-5 shrink-0">＋</div>
              <div class="min-w-0">
                <div class="text-base font-semibold whitespace-nowrap overflow-hidden text-ellipsis text-ink-5">활동 더 추가 가능</div>
                <div class="text-base text-ink-5 mt-0.5">원하는 만큼</div>
              </div>
            </div>
          </div>

          <!-- 카드 높이가 옆 카드에 맞춰 늘어나면 맺음말을 바닥에 붙여 두 카드의 마지막 줄을 맞춘다 -->
          <div class="mt-auto text-base text-ink-4 pt-3 border-t border-line leading-relaxed break-keep">
            각 활동(Activity)마다 학생별로 기록을 작성하면, 합산 문장이 <strong class="text-ink-2 font-semibold">{{ ex.name }}</strong> 영역으로 완성됩니다.
          </div>
        </div>
        </div>
        </div>
      </div>

      <!-- 담임교사 활용 가이드 -->
      <div class="flex flex-col gap-4">
        <div class="flex items-center gap-3">
          <!-- badge: 담임교사 역할 뱃지 --><span class="badge shrink-0">담임교사</span>
          <h2 class="text-xl font-semibold text-ink m-0">담임교사로 활용하기</h2>
        </div>
        <p class="text-base text-ink-3 leading-relaxed m-0">
          담임교사는 <strong class="text-ink-2 font-semibold">자율활동 · 동아리활동 · 진로활동</strong> 3개 영역(Area)의 생기부를 작성합니다.
          각 영역은 학생이 참여한 개별 행사 혹은 프로그램, 즉 <strong class="text-ink-2 font-semibold">활동(Activity)</strong>의 기록을
          하나로 합쳐서 완성됩니다. 지도교사들이 엑셀로 제공한 기재 문장을
          <strong class="text-ink-2 font-semibold">가져오기</strong> 탭으로 불러오면, 활동별 문장이 자동으로 채워지고
          합산 바이트를 실시간으로 확인하며 영역 제한을 맞출 수 있습니다.
        </p>

        <div class="flex items-center bg-base border border-line rounded-card px-6 py-4 flex-wrap gap-3">
          <div class="flex items-center gap-2 flex-1 min-w-50">
            <!-- badge: 영역 정의 라벨 뱃지 --><span class="badge hue-area hue-chip">영역 (Area)</span>
            <span class="text-base text-ink-5 shrink-0">→</span>
            <span class="text-base text-ink-3">자율활동 · 동아리활동 · 진로활동</span>
          </div>
          <div class="h-8 border-l border-line-2 shrink-0"/>
          <div class="flex items-center gap-2 flex-1 min-w-50">
            <!-- badge: 활동 정의 라벨 뱃지 --><span class="badge hue-activity hue-chip">활동 (Activity)</span>
            <span class="text-base text-ink-5 shrink-0">→</span>
            <span class="text-base text-ink-3">체육대회, 현장체험학습, 진로상담 프로그램 …</span>
          </div>
        </div>

        <!-- 3열 아니면 1열. 2열 단계를 두지 않는다 — 영역이 셋이라 2열은 한 장만 남는 줄이 생긴다. -->
        <div class="grid gap-4 grid-cols-1 lg:grid-cols-3 break-keep">
          <div v-for="area in homeroomAreas" :key="area.name"
               class="card flex flex-col gap-3">
            <!-- 배지가 제목 줄 가운데에 놓여 위로 2px 내려앉는다 — 당겨 카드 여백(p-6)과 맞춘다(실측) -->
            <div class="flex items-center gap-2 -mt-0.5">
              <!-- badge: Area 소형 뱃지 --><span class="badge hue-area hue-chip shrink-0">Area</span>
              <span class="text-lg font-semibold text-ink">{{ area.name }}</span>
            </div>
            <!-- 마지막 줄의 행간만큼 아래 여백이 커진다 — 당겨 카드 여백(p-6)과 맞춘다(실측) -->
            <div class="flex flex-col gap-2 -mb-1">
              <div v-for="act in area.activities" :key="act" class="flex items-start gap-2">
                <span class="w-2 h-2 rounded-full bg-ink-5 shrink-0 mt-2"/>
                <span class="text-base font-medium text-ink-2 leading-normal">{{ act }}</span>
              </div>
            </div>
          </div>
        </div>

        <div class="text-base text-ink-3 bg-base rounded-btn px-4 py-3 leading-relaxed border border-line">
          담임교사가 각 활동의 지도교사에게 학생별 기재 문장을 <strong class="text-ink-2 font-semibold">엑셀 파일</strong>로 받아
          <strong class="text-ink-2 font-semibold">가져오기</strong> 탭에서 불러오면, 그 문장이 해당 활동의 학생별 칸에 자동으로 입력됩니다.
          합친 문장이 영역의 바이트 수 제한을 넘는 학생은 생기부 작성 화면에 바로 표시되므로,
          어느 학생의 기록을 줄여야 하는지 빠르게 파악하고 조절할 수 있습니다.
        </div>
      </div>

      <!-- 교과교사 활용 가이드 -->
      <div class="flex flex-col gap-4">
        <div class="flex items-center gap-3">
          <!-- badge: 교과교사 역할 뱃지 --><span class="badge shrink-0">교과교사</span>
          <h2 class="text-xl font-semibold text-ink m-0">교과교사로 활용하기</h2>
        </div>
        <p class="text-base text-ink-3 leading-relaxed m-0">
          교과교사는 담당 과목의 <strong class="text-ink-2 font-semibold">세부능력 및 특기사항(세특)</strong>을 작성합니다.
          세특 하나가 <strong class="text-ink-2 font-semibold">영역(Area)</strong>이 되고, 수행평가 · 수업태도처럼 세특을 구성하는
          개별 항목이 <strong class="text-ink-2 font-semibold">활동(Activity)</strong>이 됩니다. 항목마다 문장을 별도로 작성한 뒤
          합산 바이트를 확인하며 완성도 높은 세특을 만들 수 있습니다.
        </p>

        <div class="flex items-center bg-base border border-line rounded-card px-6 py-4 flex-wrap gap-3">
          <div class="flex items-center gap-2 flex-1 min-w-50">
            <!-- badge: 영역 정의 라벨 뱃지 --><span class="badge hue-area hue-chip">영역 (Area)</span>
            <span class="text-base text-ink-5 shrink-0">→</span>
            <span class="text-base text-ink-3">세부능력 및 특기사항 (과목명)</span>
          </div>
          <div class="h-8 border-l border-line-2 shrink-0"/>
          <div class="flex items-center gap-2 flex-1 min-w-50">
            <!-- badge: 활동 정의 라벨 뱃지 --><span class="badge hue-activity hue-chip">활동 (Activity)</span>
            <span class="text-base text-ink-5 shrink-0">→</span>
            <span class="text-base text-ink-3">수행평가 1, 수행평가 2, 수업 태도 …</span>
          </div>
        </div>

        <!-- 예시는 2열, 폭이 좁으면 1열 -->
        <div class="grid gap-4 grid-duo-card break-keep">
        <div v-for="ex in subjectExamples" :key="ex.name" class="card flex flex-col gap-3">
          <!-- 배지가 제목 줄 가운데에 놓여 위로 2px 내려앉는다 — 당겨 카드 여백(p-6)과 맞춘다(실측) -->
          <div class="flex items-center gap-2 -mt-0.5">
            <!-- badge: Area 소형 뱃지 --><span class="badge hue-area hue-chip shrink-0">Area</span>
            <span class="text-lg font-semibold text-ink min-w-0">{{ ex.name }}</span>
          </div>
          <div class="flex flex-col gap-2 flex-1">
            <div v-for="act in ex.activities" :key="act.name" class="flex items-start gap-2">
              <span class="w-2 h-2 rounded-full bg-ink-5 shrink-0 mt-2"/>
              <div>
                <div class="text-base font-medium text-ink-2 leading-normal">{{ act.name }}</div>
                <div class="text-base text-ink-5 mt-0.5">{{ act.desc }}</div>
              </div>
            </div>
          </div>
          <div class="text-base text-ink-4 pt-3 border-t border-line leading-relaxed">
            세 활동의 문장을 합치면 <strong class="text-ink-2 font-semibold">{{ ex.short }}</strong>이 완성됩니다.
          </div>
        </div>
        </div>

        <div class="text-base text-ink-3 bg-base rounded-btn px-4 py-3 leading-relaxed border border-line">
          담당 과목마다 생기부 파일을 따로 만들어도 되고, 생기부 파일 하나에 여러 과목을 각각 영역으로 추가해 함께 관리해도 됩니다.
          학기 초에는 나이스에서 다운로드 받은 과목별 세특 엑셀을 <strong class="text-ink-2 font-semibold">빠른 시작</strong>으로 가져오면 과목마다 영역과 학생 배정이 바로 준비됩니다.
          맡은 학생이 많을수록, 학생과 활동을 한 화면에서 보며 입력하는 격자형 생기부 작성 화면이 큰 도움이 됩니다.
        </div>
      </div>

    </div>
  </div>
</template>
