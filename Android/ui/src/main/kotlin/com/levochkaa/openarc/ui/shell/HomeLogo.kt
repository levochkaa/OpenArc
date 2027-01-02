package com.levochkaa.openarc.ui.shell

import android.annotation.SuppressLint
import android.content.Context
import android.content.SharedPreferences
import android.graphics.Bitmap
import android.graphics.BitmapShader
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.graphics.Shader
import android.view.Choreographer
import android.view.MotionEvent
import android.view.VelocityTracker
import android.view.View
import android.view.ViewConfiguration
import androidx.core.graphics.PathParser
import androidx.core.graphics.withSave
import com.levochkaa.openarc.ui.kit.Haptics
import com.levochkaa.openarc.ui.kit.Motion
import com.levochkaa.openarc.ui.kit.Spring
import com.levochkaa.openarc.ui.kit.SpringValue
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.settings.AppIcons
import kotlin.math.IEEErem
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.ceil
import kotlin.math.cos
import kotlin.math.exp
import kotlin.math.floor
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min
import kotlin.math.round
import kotlin.math.sin
import kotlin.random.Random

/**
 * The home: the app's mark in the middle of the empty backdrop, to play with. A touch lifts it, a finger drags it, two
 * turn and scale it, and let go it springs back. A finger moving beside it turns it by the angle it passes around the
 * middle; let go moving, the mark flies on, slowing down, to an upright turn ahead, let go at rest it rolls to the
 * nearest one. Turning, it ticks as a dial does. Its colors and light stay put on the screen while it turns. The colors
 * are those of the launcher icon the person chose.
 */
class HomeLogo(context: Context) : View(context) {
    private val leg = path(LEG)
    private val arch = path(ARCH)
    private val pieces = Path()
    private val size = RectF()
    private val middleX: Float
    private val middleY: Float

    private val ring = stroke(0x1AFFFFFF, 2 * (OUTLINE + RING))
    private val outline = stroke(Color.BLACK, 2 * OUTLINE)
    private val archPaint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val legPaint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val archLine = line()
    private val legLine = line()
    private val grain = Paint(Paint.ANTI_ALIAS_FLAG)

    /** Their colors stay put on the screen while the mark turns. */
    private val held = listOf(outline, legPaint, archPaint)
    private val light = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = 0x99FFFFFF.toInt() }
    private val moved = Path()
    private val matrix = Matrix()
    private val side: Float

    private val iconChoice = AppIcons.choice(context)
    private val onIconChoice = SharedPreferences.OnSharedPreferenceChangeListener { _, _ -> showIcon() }

    private var look = HomeLogoLook.ORIGINAL
        set(value) {
            if (field === value) return
            field = value
            paint()
        }

    /** Where the shapes stand in the window: the middle of the space the bars and a fold leave. */
    private var homeX = 0f
    private var homeY = 0f

    /** 0 at rest, 1 held: how far the mark is lifted. */
    private val lift = SpringValue(0f) { invalidate() }
    private val shiftX = SpringValue(0f) { invalidate() }
    private val shiftY = SpringValue(0f) { invalidate() }
    private val zoom = SpringValue(1f) { invalidate() }
    private val turn = SpringValue(0f) { invalidate() }

    /** The wheel's turn, in radians. */
    private var spin = 0f
    private val roll = Choreographer.FrameCallback(::roll)
    private var rollFrom = 0f
    private var rollEnd = 0f
    private var rollStart = 0L
    private val ticks = WheelTicks()

    init {
        val scale = (dp(WIDTH) - 2 * dp(OUTLINE + RING)) / run {
            pieces.addPath(leg)
            pieces.addPath(arch)
            @Suppress("DEPRECATION") // The one without the flag needs Android 15.
            pieces.computeBounds(size, true)
            size.width()
        }
        matrix.setTranslate(-size.left, -size.top)
        matrix.postScale(scale, scale)
        matrix.postTranslate(dp(OUTLINE + RING), dp(OUTLINE + RING))
        for (path in listOf(leg, arch, pieces)) path.transform(matrix)
        middleX = dp(WIDTH) / 2
        middleY = size.height() * scale / 2 + dp(OUTLINE + RING)
        side = hypot(middleX, middleY)
        grain.shader = grain()
        paint()
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
    }

    fun place(x: Float, y: Float) {
        homeX = x
        homeY = y
        invalidate()
    }

    /** The icon is looked up only while the home shows: a launch into a page does not wait for it. */
    override fun onVisibilityAggregated(isVisible: Boolean) {
        super.onVisibilityAggregated(isVisible)
        iconChoice.unregisterOnSharedPreferenceChangeListener(onIconChoice)
        if (!isVisible) return
        iconChoice.registerOnSharedPreferenceChangeListener(onIconChoice)
        showIcon()
    }

    private fun showIcon() {
        look = HomeLogoLook.of(AppIcons(context).current?.key)
    }

    private fun paint() {
        outline.shader = gradient(look.outline)
        legPaint.shader = gradient(look.leg)
        archPaint.shader = gradient(look.arch)
        for ((paint, color) in listOf(legLine to look.legLine, archLine to look.archLine)) {
            paint.color = color ?: Color.TRANSPARENT
            if (color == null) paint.clearShadowLayer() else paint.setShadowLayer(dp(GLOW), 0f, 0f, color)
        }
        invalidate()
    }

    private fun line() = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = dp(LINE)
        strokeJoin = Paint.Join.ROUND
    }

    private fun stroke(color: Int, width: Float) = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        this.color = color
        style = Paint.Style.FILL_AND_STROKE
        strokeWidth = dp(width)
        strokeJoin = Paint.Join.ROUND
    }

    /** The colors from the top left to the bottom right, across the middle of the square the mark turns in. */
    private fun gradient(colors: List<Int>): LinearGradient {
        val stops = if (colors.size > 1) colors else colors + colors
        val places = FloatArray(stops.size) { 0.22f + 0.56f * it / (stops.size - 1) }
        return LinearGradient(
            middleX - side, middleY - side, middleX + side, middleY + side, stops.toIntArray(), places, Shader.TileMode.CLAMP,
        )
    }

    /** Fine light and dark speckles, as on printed paper. */
    private fun grain(): Shader {
        val random = Random(7)
        val pixels = IntArray(GRAIN * GRAIN) {
            (if (random.nextBoolean()) 0xFFFFFF else 0) or (random.nextInt(35) shl 24)
        }
        val bitmap = Bitmap.createBitmap(pixels, GRAIN, GRAIN, Bitmap.Config.ARGB_8888)
        return BitmapShader(bitmap, Shader.TileMode.REPEAT, Shader.TileMode.REPEAT)
    }

    override fun onDraw(canvas: Canvas) {
        val angle = turn.value + spin
        val degrees = Math.toDegrees(angle.toDouble()).toFloat()
        val scale = (1 + (LIFTED - 1) * lift.value) * zoom.value
        canvas.save()
        canvas.translate(homeX + shiftX.value, homeY + shiftY.value)
        canvas.scale(scale, scale)
        canvas.rotate(degrees)
        canvas.translate(-middleX, -middleY)
        // The shadow falls down the screen whichever way the mark is turned.
        val shadow = (lift.value.coerceIn(0f, 1f) * 0.35f * 255).toInt()
        if (shadow > 0) {
            outline.setShadowLayer(dp(18f), dp(10f) * sin(angle), dp(10f) * cos(angle), shadow shl 24)
        } else {
            outline.clearShadowLayer()
        }
        matrix.setRotate(-degrees, middleX, middleY)
        for (paint in held) paint.shader.setLocalMatrix(matrix)
        canvas.drawPath(pieces, ring)
        canvas.drawPath(pieces, outline)
        canvas.drawPath(leg, legPaint)
        canvas.drawPath(arch, archPaint)
        canvas.drawPath(pieces, grain)
        // The light is the shapes less themselves moved away from the screen's top left.
        val shine = dp(SHINE)
        matrix.setTranslate(shine * cos(angle) + shine * sin(angle), shine * cos(angle) - shine * sin(angle))
        moved.set(pieces)
        moved.transform(matrix)
        canvas.withSave {
            clipOutPath(moved)
            drawPath(pieces, light)
        }
        if (look.legLine != null) canvas.drawPath(leg, legLine)
        if (look.archLine != null) canvas.drawPath(arch, archLine)
        canvas.restore()
    }

    // Touch

    private val slop = ViewConfiguration.get(context).scaledTouchSlop
    private var velocity: VelocityTracker? = null
    private var isHeld = false
    private var isSpinning = false
    private var downX = 0f
    private var downY = 0f
    private var lastX = 0f
    private var lastY = 0f
    private var startX = 0f
    private var startY = 0f
    private var startDistance = 0f
    private var startAngle = 0f

    private fun isOnMark(x: Float, y: Float) = abs(x - homeX - shiftX.value) < middleX + dp(12f) &&
        abs(y - homeY - shiftY.value) < middleY + dp(12f)

    @SuppressLint("ClickableViewAccessibility") // A toy: there is nothing to click.
    override fun onTouchEvent(event: MotionEvent): Boolean {
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                downX = event.x
                downY = event.y
                velocity = VelocityTracker.obtain()
                isSpinning = false
                isHeld = isOnMark(event.x, event.y)
                if (isHeld) hold(event)
            }
            MotionEvent.ACTION_POINTER_DOWN -> {
                if (!isHeld && !isSpinning && isOnMark(event.getX(event.actionIndex), event.getY(event.actionIndex))) {
                    isHeld = true
                    hold(event)
                }
                if (isHeld) rebase(event, event.pointerCount)
            }
            MotionEvent.ACTION_POINTER_UP -> if (isHeld) rebase(event, event.pointerCount - 1, without = event.actionIndex)
            MotionEvent.ACTION_MOVE -> if (isHeld) drag(event) else spin(event)
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                if (isHeld) land() else if (isSpinning) letGo(event)
                isHeld = false
                velocity?.recycle()
                velocity = null
            }
        }
        velocity?.addMovement(event)
        return true
    }

    private fun hold(event: MotionEvent) {
        Haptics.medium(this)
        lift.animateTo(1f, Spring(0.16f), threshold = 0.002f)
        rebase(event, 1)
    }

    /** Takes the fingers down now as where the mark is held, so one more or one less moves nothing. */
    private fun rebase(event: MotionEvent, count: Int, without: Int = -1) {
        val fingers = (0 until event.pointerCount).filter { it != without }.take(minOf(count, 2))
        val x = fingers.map(event::getX)
        val y = fingers.map(event::getY)
        startX = x.average().toFloat() - shiftX.value
        startY = y.average().toFloat() - shiftY.value
        for (value in listOf(shiftX, shiftY, zoom, turn)) value.snapTo(value.value)
        if (fingers.size < 2) return
        startDistance = hypot(x[1] - x[0], y[1] - y[0]) / zoom.value
        startAngle = atan2(y[1] - y[0], x[1] - x[0]) - turn.value
        catchTicks()
    }

    /** Starts counting from where the mark is now, without a tick. */
    private fun catchTicks() {
        ticks.pass(turn.value + spin, System.nanoTime())
    }

    private fun tick() {
        if (ticks.pass(turn.value + spin, System.nanoTime())) Haptics.selection(this)
    }

    private fun drag(event: MotionEvent) {
        val two = event.pointerCount > 1
        val x = if (two) (event.getX(0) + event.getX(1)) / 2 else event.x
        val y = if (two) (event.getY(0) + event.getY(1)) / 2 else event.y
        shiftX.snapTo(x - startX)
        shiftY.snapTo(y - startY)
        if (!two) return
        val dx = event.getX(1) - event.getX(0)
        val dy = event.getY(1) - event.getY(0)
        zoom.snapTo((hypot(dx, dy) / startDistance.coerceAtLeast(1f)).coerceIn(0.5f, 2.5f))
        turn.snapTo(nearest(atan2(dy, dx) - startAngle, turn.value))
        tick()
    }

    /** The same angle a whole number of turns closer to [to]. */
    private fun nearest(angle: Float, to: Float): Float = angle - round((angle - to) / FULL) * FULL

    private fun land() {
        Haptics.light(this)
        lift.animateTo(0f, LANDING, threshold = 0.002f)
        zoom.animateTo(1f, LANDING, threshold = 0.002f)
        turn.animateTo(0f, LANDING, threshold = 0.002f)
        shiftX.animateTo(0f, LANDING)
        shiftY.animateTo(0f, LANDING)
    }

    private fun spin(event: MotionEvent) {
        if (!isSpinning) {
            if (hypot(event.x - downX, event.y - downY) < slop) return
            isSpinning = true
            Choreographer.getInstance().removeFrameCallback(roll)
            catchTicks()
            // The turn counts from where the finger came down, not from where the slop ended.
            lastX = downX
            lastY = downY
        }
        spin += wheelTurn(lastX - homeX, lastY - homeY, event.x - homeX, event.y - homeY, dp(HUB))
        tick()
        invalidate()
        lastX = event.x
        lastY = event.y
    }

    private fun letGo(event: MotionEvent) {
        val tracker = velocity ?: return
        tracker.computeCurrentVelocity(1000)
        val speed = flingSpeed(event.x - homeX, event.y - homeY, tracker.xVelocity, tracker.yVelocity, dp(HUB), dp(FLUNG_RADIUS))
        rollEnd = wheelLanding(spin, speed)
        rollFrom = spin - rollEnd
        rollStart = 0
        if (abs(rollFrom) < 0.001f || !Motion.isOn) {
            spin = 0f
            invalidate()
        } else {
            Choreographer.getInstance().postFrameCallback(roll)
        }
    }

    private fun roll(now: Long) {
        if (rollStart == 0L) rollStart = now
        val time = (now - rollStart) / 1e9f
        // It starts off at once, as fast as it takes to spend the whole turn left while its speed falls.
        val left = rollFrom * exp(-time / COAST)
        if (abs(left) < 0.004f && time > 0.1f || !isAttachedToWindow) {
            spin = 0f
        } else {
            spin = rollEnd + left
            // Held while it rolls, the mark ticks by the fingers.
            if (!isHeld) tick()
            Choreographer.getInstance().postFrameCallback(roll)
        }
        invalidate()
    }

    companion object {
        const val WIDTH = 150f
        private const val OUTLINE = 4.5f

        /** A faint rim outside the outline. */
        private const val RING = 2.5f

        /** The lines along the shapes' edges, for an icon drawn with them, and how far they glow. */
        private const val LINE = 3f
        private const val GLOW = 7f

        /** How far the light reaches in from an edge facing it. */
        private const val SHINE = 1.2f
        private const val LIFTED = 1.2f
        private const val GRAIN = 96
        private const val FULL = (2 * PI).toFloat()
        private val LANDING = Spring(0.55f, 0.3f)

        /** How close to the middle a finger turns nothing. */
        private const val HUB = 8f

        /**
         * The radius of the wheel a finger flings: let go, the mark goes on as fast as a wheel this small rolls under
         * the finger, however far from the middle the finger is.
         */
        private const val FLUNG_RADIUS = 48f

        /** The shapes as drawn in mark.py, in a 1020 by 600 box. */
        private const val LEG = "M195,300C220.8,257.4 278.9,225 330,225C359.5,225 453,257.2 453,282" +
            "C453,288.1 431.4,300.8 424,313L273.76,557.63Q268,567 257,567L44,567Q33,567 38.71,557.6Z"
        private const val ARCH = "M584,300C537.8,223.9 447.6,165 360,165C325.2,165 305.2,170 273,178" +
            "C313,89.1 408.1,26 508,26C615.1,26 684.6,80.1 738,168L975.28,557.61" +
            "Q981,567 970,567L757,567Q746,567 740.29,557.6Z"

        private fun path(data: String) = PathParser.createPathFromPathData(data)
    }
}

/**
 * The angle, in radians, a finger passes around the wheel's middle on its way from ([fromX], [fromY]) to ([toX], [toY]),
 * both from the middle: the wheel turns by as much. Closer than [hub] the direction to the middle means nothing.
 */
internal fun wheelTurn(fromX: Float, fromY: Float, toX: Float, toY: Float, hub: Float): Float =
    if (minOf(hypot(fromX, fromY), hypot(toX, toY)) <= hub) 0f else atan2(fromX * toY - fromY * toX, fromX * toX + fromY * toY)

/**
 * How fast, in radians a second, a finger let go at ([x], [y]) from the middle, moving at ([speedX], [speedY]), flings
 * the wheel of [radius].
 */
internal fun flingSpeed(x: Float, y: Float, speedX: Float, speedY: Float, hub: Float, radius: Float): Float {
    val distance = hypot(x, y)
    return if (distance <= hub) 0f else (x * speedY - y * speedX) / distance / radius
}

/** The speed of a flung wheel, in radians a second, above which it always goes on in its direction, never back. */
private const val ROLL_ON = 2.5f

/** Seconds a released wheel's speed takes to fall by e. */
private const val COAST = 0.5f

/**
 * The upright turn a wheel at [spin] let go at [velocity] comes to: the one nearest to where its speed carries it, and
 * at least the next one ahead; for a wheel let go at rest, the nearest.
 */
internal fun wheelLanding(spin: Float, velocity: Float): Float {
    val full = (2 * PI).toFloat()
    if (abs(velocity) <= ROLL_ON) return round(spin / full) * full
    val carried = round((spin + velocity * COAST) / full)
    return full * if (velocity > 0) max(carried, floor(spin / full) + 1) else min(carried, ceil(spin / full) - 1)
}

/** The ticks of the turning mark: five to a quarter turn, halfway between the stops, so one standing upright is clear of them. */
internal class WheelTicks {
    /** The stop the mark is at, in radians. */
    private var stop = 0f
    private var lastTick: Long? = null

    /** Moves to [angle] and returns whether to tick at [now], in nanoseconds. Whole turns in [angle] do not count. */
    fun pass(angle: Float, now: Long): Boolean {
        val past = (angle - stop).IEEErem((2 * PI).toFloat())
        if (abs(past) <= STEP / 2 + SLACK) return false
        stop += round(past / STEP) * STEP
        if (lastTick?.let { now - it < GAP } == true) return false
        lastTick = now
        return true
    }

    private companion object {
        const val STEP = (PI / 10).toFloat()

        /** How far past the halfway line a tick comes, so a finger resting on the line does not rattle. */
        const val SLACK = (PI / 180).toFloat()

        /** The shortest time between ticks: a fast spin buzzes evenly instead of flooding the haptics. */
        const val GAP = 30_000_000L
    }
}
