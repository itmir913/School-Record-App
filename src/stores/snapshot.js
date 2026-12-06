import {defineStore} from 'pinia'
import {invoke} from '@tauri-apps/api/core'

export const useSnapshotStore = defineStore('snapshot', () => {
    async function fetchSnapshots() {
        return await invoke('get_snapshots')
    }

    // 메모의 빈 값 정규화는 여기 한 곳에서 한다. 컴포넌트는 입력값을 그대로 넘기고,
    // Rust는 받은 Option을 그대로 쓴다.
    async function createSnapshot(memo) {
        return await invoke('create_snapshot', {memo: memo?.trim() || null})
    }

    // 저장된 값(정규화한 뒤)을 돌려준다. 호출자가 목록의 해당 항목을 제자리 갱신하는 데 쓴다.
    async function updateSnapshotMemo(snapshotId, memo) {
        const stored = memo?.trim() || null
        await invoke('update_snapshot_memo', {snapshotId, memo: stored})
        return stored
    }

    async function restoreSnapshot(snapshotId) {
        await invoke('restore_snapshot', {snapshotId})
    }

    return {fetchSnapshots, createSnapshot, updateSnapshotMemo, restoreSnapshot}
})
