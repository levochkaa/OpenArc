package com.levochkaa.openarc.ui.ai

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Rect
import android.view.GestureDetector
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import androidx.core.view.isVisible
import androidx.lifecycle.lifecycleScope
import androidx.recyclerview.widget.LinearLayoutManager
import androidx.recyclerview.widget.RecyclerView
import com.levochkaa.openarc.data.ai.AiFailure
import com.levochkaa.openarc.data.ai.AiProviderKind
import com.levochkaa.openarc.data.ai.ChatState
import com.levochkaa.openarc.data.ai.ChatTurn
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.kit.MATCH
import com.levochkaa.openarc.ui.kit.Sheet
import com.levochkaa.openarc.ui.kit.TextStyle
import com.levochkaa.openarc.ui.kit.WRAP
import com.levochkaa.openarc.ui.kit.WindowEdges
import com.levochkaa.openarc.ui.kit.activity
import com.levochkaa.openarc.ui.kit.asButton
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.hideKeyboard
import com.levochkaa.openarc.ui.kit.padding
import com.levochkaa.openarc.ui.kit.text
import com.levochkaa.openarc.ui.kit.window
import com.levochkaa.openarc.ui.kit.withNight
import kotlin.math.max
import kotlin.math.min
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlin.math.abs

/**
 * A chat in place of a tab's page: the talk, and the field under it. It fills the window and keeps clear of the bars by
 * itself. The answer goes on while the view is off screen.
 */
@SuppressLint("ViewConstructor")
class ChatView(
    context: Context,
    private val shell: Shell,
    val chatId: String,
    private val isPrivate: Boolean = shell.workspace.state.value.tabs.any { it.chatId == chatId && it.isPrivate },
) : FrameLayout(context.withNight(true)) {
    private val ai = shell.services.ai
    private val thread = ai.chats.open(chatId, isPrivate)
    private val composer = ChatComposer(getContext(), shell) { shell.toast(it) }
    private val heading = getContext().text(TextStyle.HEADLINE).apply {
        gravity = Gravity.CENTER
        padding(dp(20))
        maxLines = 1
        asButton()
        setOnClickListener { chooseModel() }
    }

    private val announcer = Announcer(getContext())
    private val transcript = Transcript(getContext())
    private var edges = WindowEdges()
    private var updates: Job? = null
    private var wasAnswering = false
    private var wasSaved = true

    /** Pixels the window's bar covers at the bottom. */
    var barHeight = 0
        set(value) {
            if (field == value) return
            field = value
            requestLayout()
        }

    /** The first question, or nothing in a new chat. */
    val title: String get() = thread.title.orEmpty()

    init {
        setBackgroundColor(0xFF1C1C1E.toInt())
        addView(announcer, LayoutParams(1, 1))
        addView(transcript)
        addView(heading)
        addView(composer)
        composer.onSend = ::ask
        composer.onStop = thread::stop
        context.window.onEdges(this) {
            edges = it
            requestLayout()
        }
    }

    /** Asks in this chat. The provider must be set up, see [AiSetup.whenChatReady]; if it is not, the talk says so. */
    fun ask(question: String) {
        transcript.followsNext = true
        thread.ask(question)
    }

    /** Another tab shows: the keyboard and dictation end, the answer goes on. */
    fun onHide() {
        composer.microphone.stop()
        context.window.hideKeyboard()
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        updates = context.activity.lifecycleScope.launch {
            launch { ai.chatProvider.flow.collect { heading.text = kind.title } }
            thread.state.collect { state ->
                val rows = withContext(Dispatchers.Default) { transcript.rows(state.turns) }
                show(state, rows)
                // Ten times a second is as fast as anyone reads.
                if (state.isAnswering) delay(100)
            }
        }
    }

    override fun onDetachedFromWindow() {
        updates?.cancel()
        super.onDetachedFromWindow()
    }

    private val kind: AiProviderKind get() = if (isPrivate) AiProviderKind.ON_DEVICE else ai.chatKind

    private fun show(state: ChatState, rows: List<ChatRow>) {
        composer.isAnswering = state.isAnswering
        transcript.show(rows)
        val turn = state.turns.lastOrNull()
        if (wasAnswering && !state.isAnswering && turn != null) {
            announcer.say(turn.failure?.let { problem(it).text } ?: ChatRows.spoken(rows))
        }
        // Whether an answer was saved comes a moment after its end.
        if ((wasAnswering || wasSaved) && !state.isAnswering && !state.isSaved) {
            shell.toast(context.getString(R.string.oa_tabs_could_not_be_saved_try_again))
        }
        wasAnswering = state.isAnswering
        wasSaved = state.isSaved
    }

    private fun problem(failure: AiFailure) = AiProblem.of(context, failure, kind, ai, isPrivate)

    private fun chooseModel() {
        if (!isPrivate) Sheet.show(context.activity, AiProvidersScreen(context.activity, shell))
    }

    private fun help(failure: AiFailure, step: AiProblem.Step) {
        when (step) {
            AiProblem.Step.SIGN_IN -> AiSetup.signIn(context, shell) { thread.retry() }
            AiProblem.Step.SET_UP -> if (failure.reason == AiFailure.Reason.NOT_READY && !isPrivate) {
                AiSetup.whenChatReady(context, shell) { thread.retry() }
            } else {
                Sheet.show(context.activity, AiProvidersScreen(context.activity, shell))
            }
            else -> thread.retry()
        }
    }

    // Layout

    override fun onMeasure(widthSpec: Int, heightSpec: Int) {
        val width = MeasureSpec.getSize(widthSpec)
        val height = MeasureSpec.getSize(heightSpec)
        setMeasuredDimension(width, height)
        val room = edges.columnEnd(width) - edges.bars.left
        val bottom = maxOf(barHeight, edges.bottom)
        composer.setMaxHeight((height - edges.bars.top - bottom) / 3)
        composer.measure(exactly(min(dp(656), room - dp(24))), MeasureSpec.makeMeasureSpec(height, MeasureSpec.AT_MOST))
        announcer.measure(exactly(1), exactly(1))
        // With the keyboard up a low window has no room for more than the talk.
        heading.isVisible = height - bottom >= dp(300)
        heading.measure(MeasureSpec.makeMeasureSpec(room, MeasureSpec.AT_MOST), exactly(dp(48)))
        val top = transcriptTop()
        val talk = height - bottom - dp(16) - composer.measuredHeight - top
        val side = max(dp(20), (room - dp(640)) / 2 + dp(20))
        transcript.setPadding(side, 0, side, 0)
        transcript.measure(exactly(room), exactly(max(0, talk)))
    }

    private fun transcriptTop() = max(dp(10), edges.bars.top) + if (heading.isVisible) dp(48) else 0

    private fun exactly(size: Int) = MeasureSpec.makeMeasureSpec(max(0, size), MeasureSpec.EXACTLY)

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        val start = edges.bars.left
        val room = edges.columnEnd(width) - start
        val headingLeft = start + (room - heading.measuredWidth) / 2
        val headingTop = max(dp(10), edges.bars.top)
        heading.layout(headingLeft, headingTop, headingLeft + heading.measuredWidth, headingTop + heading.measuredHeight)
        val talk = transcriptTop()
        transcript.layoutKeepingEnd(start, talk, start + transcript.measuredWidth, talk + transcript.measuredHeight)
        announcer.layout(start, talk, start + 1, talk + 1)
        val composerLeft = start + (room - composer.measuredWidth) / 2
        val composerBottom = height - maxOf(barHeight, edges.bottom) - dp(8)
        composer.layout(
            composerLeft, composerBottom - composer.measuredHeight, composerLeft + composer.measuredWidth, composerBottom,
        )
    }

    /** The talk's list. It follows a new question to the top edge, and nothing moves once the person scrolled up. */
    private inner class Transcript(context: Context) : RecyclerView(context) {
        private val manager = LinearLayoutManager(context)
        private val rowAdapter = Adapter()
        private var shown = emptyList<ChatRow>()

        /** The person just asked, wherever they had scrolled. */
        var followsNext = true

        /** The rows of turns that no longer change. */
        private val finished = HashMap<Int, Pair<ChatTurn, List<ChatRow>>>()

        init {
            layoutManager = manager
            adapter = rowAdapter
            itemAnimator = null
            clipToPadding = false
            overScrollMode = OVER_SCROLL_IF_CONTENT_SCROLLS
            isVerticalFadingEdgeEnabled = true
            setFadingEdgeLength(dp(14))
            addItemDecoration(object : ItemDecoration() {
                override fun getItemOffsets(outRect: Rect, view: View, parent: RecyclerView, state: State) {
                    val position = getChildAdapterPosition(view)
                    if (position == 0) outRect.top = dp(16)
                    if (position == shown.lastIndex) outRect.bottom = dp(14)
                }
            })
            addOnScrollListener(object : OnScrollListener() {
                override fun onScrolled(recyclerView: RecyclerView, dx: Int, dy: Int) {
                    if (dy < 0 && scrollState == SCROLL_STATE_DRAGGING && edges.keyboard > 0) this@ChatView.context.window.hideKeyboard()
                }
            })
            val taps = GestureDetector(
                context,
                object : GestureDetector.SimpleOnGestureListener() {
                    override fun onSingleTapUp(event: MotionEvent): Boolean {
                        if (edges.keyboard > 0) this@ChatView.context.window.hideKeyboard()
                        return false
                    }

                    // A talk too short to scroll is pulled down all the same.
                    override fun onScroll(start: MotionEvent?, event: MotionEvent, distanceX: Float, distanceY: Float): Boolean {
                        if (edges.keyboard > 0 && -distanceY > abs(distanceX)) this@ChatView.context.window.hideKeyboard()
                        return false
                    }
                },
            )
            addOnItemTouchListener(object : SimpleOnItemTouchListener() {
                override fun onInterceptTouchEvent(view: RecyclerView, event: MotionEvent): Boolean {
                    taps.onTouchEvent(event)
                    return false
                }
            })
        }

        /** Runs off the main thread, one call at a time. */
        fun rows(turns: List<ChatTurn>): List<ChatRow> = turns.flatMapIndexed { index, turn ->
            if (index == turns.lastIndex) return@flatMapIndexed ChatRows.of(turn, isLast = true)
            finished[index]?.takeIf { it.first == turn }?.second
                ?: ChatRows.of(turn, isLast = false).also { finished[index] = turn to it }
        }

        fun show(rows: List<ChatRow>) {
            val follows = followsNext || isNearEnd()
            val old = shown
            val from = ChatRows.firstDifference(old, rows)
            shown = rows
            // The end's room belongs to the last row.
            val same = min(old.size, rows.size)
            if (from < same) rowAdapter.notifyItemRangeChanged(from, same - from, Unit)
            if (rows.size > old.size) rowAdapter.notifyItemRangeInserted(old.size, rows.size - old.size)
            if (rows.size < old.size) rowAdapter.notifyItemRangeRemoved(rows.size, old.size - rows.size)
            if (rows.size != old.size) invalidateItemDecorations()
            if (follows && scrollState == SCROLL_STATE_IDLE) follow(old.isEmpty())
            if (rows.isNotEmpty()) followsNext = false
        }

        /** Brings the last question up to the top edge, as far as the answer reaches, and never back down. */
        private fun follow(isFirst: Boolean) {
            val question = shown.indexOfLast { it is ChatRow.Question }
            if (question < 0) return
            val view = manager.findViewByPosition(question)
            val isBelow = if (view == null) question > manager.findFirstVisibleItemPosition() else view.top > dp(16)
            if (isFirst || isBelow) manager.scrollToPositionWithOffset(question, if (question == 0) 0 else dp(16))
        }

        private fun isNearEnd(): Boolean {
            if (shown.isEmpty()) return true
            val last = manager.findViewByPosition(shown.lastIndex) ?: return false
            return last.bottom + dp(14) - height < dp(44)
        }

        /** The end stays in sight when the keyboard or the field takes room. */
        fun layoutKeepingEnd(left: Int, top: Int, right: Int, bottom: Int) {
            val lost = height - (bottom - top)
            val keepsEnd = lost > 0 && isLaidOut && isNearEnd()
            layout(left, top, right, bottom)
            if (keepsEnd) scrollBy(0, lost)
        }

        private inner class Holder(view: View) : ViewHolder(view)

        private inner class Adapter : RecyclerView.Adapter<Holder>() {
            override fun getItemCount() = shown.size

            override fun getItemViewType(position: Int) = when (shown[position]) {
                is ChatRow.Question -> 0
                is ChatRow.Text -> 1
                is ChatRow.Code -> 2
                is ChatRow.Table -> 3
                is ChatRow.Rule -> 4
                ChatRow.Waiting -> 5
                is ChatRow.Note -> 6
                is ChatRow.Actions -> 7
            }

            override fun onCreateViewHolder(parent: ViewGroup, type: Int): Holder {
                val view = when (type) {
                    0 -> QuestionCell(context)
                    1 -> TextCell(context) { shell.open(it) }
                    2 -> CodeCell(context) { shell.open(it) }
                    3 -> TableCell(context) { shell.open(it) }
                    4 -> RuleCell(context)
                    5 -> WaitingCell(context)
                    6 -> NoteCell(context)
                    else -> ActionsCell(context)
                }
                view.layoutParams = LayoutParams(MATCH, WRAP)
                return Holder(view)
            }

            override fun onBindViewHolder(holder: Holder, position: Int) {
                when (val row = shown[position]) {
                    is ChatRow.Question -> (holder.itemView as QuestionCell).bind(row, isFirst = position == 0)
                    is ChatRow.Text -> (holder.itemView as TextCell).bind(row)
                    is ChatRow.Code -> (holder.itemView as CodeCell).bind(row)
                    is ChatRow.Table -> (holder.itemView as TableCell).bind(row)
                    is ChatRow.Rule -> (holder.itemView as RuleCell).bind(row)
                    ChatRow.Waiting -> {}
                    is ChatRow.Note -> bind(holder.itemView as NoteCell, row, isLast = position >= shown.lastIndex - 1)
                    is ChatRow.Actions -> (holder.itemView as ActionsCell).bind(
                        row, onReport = { ReportScreen.show(this@ChatView.context, shell, row.answer, row.answeredBy) }, onRetry = ::retry,
                    )
                }
            }

            private fun bind(cell: NoteCell, row: ChatRow.Note, isLast: Boolean) {
                val failure = row.failure
                if (failure == null) return cell.bind(context.getString(R.string.oa_browser_chat_stopped), null) {}
                val problem = problem(failure)
                val step = when (problem.step) {
                    AiProblem.Step.SIGN_IN -> context.getString(R.string.oa_sign_in)
                    AiProblem.Step.SET_UP -> context.getString(R.string.oa_choose_a_model)
                    // Retry stands under the answer.
                    else -> null
                }
                cell.bind(problem.text, step.takeIf { isLast }) { help(failure, problem.step) }
            }
        }
    }

    private fun retry() {
        transcript.followsNext = true
        thread.retry()
    }
}
